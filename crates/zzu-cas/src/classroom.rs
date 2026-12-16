//! 空教室查询：教室目录（校区 / 楼栋 / 房型 / 楼层 / 节次）与按日期的占用情况。
//!
//! 教务的教室查询是「先选条件、再翻页」的两段式：
//! 目录接口给出可选的校区、楼栋、房型、楼层与节次，占用接口按
//! `日期 + 条件 + 页码` 返回每间教室当天的排课/考试占用。
//! 上游实测每页 44 条最稳（100 条约 1 秒、1000 条约 25 秒以上），
//! 所以默认页大小取 44，全量抓取按 4 路并发、最多 40 页封顶。

use serde::Serialize;
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::eas::{integer_of, text_of};
use crate::{CasError, EasClient};

/// 默认每页教室数。
pub const DEFAULT_CLASSROOM_PAGE_SIZE: u32 = 44;
/// 单页上限。
pub const MAX_CLASSROOM_PAGE_SIZE: u32 = 200;
/// 全量抓取的页数上限。
pub const MAX_CLASSROOM_PAGES: u32 = 40;
/// 全量抓取的并发请求数。
const PAGE_CONCURRENCY: usize = 4;

/// 目录节点（校区、楼栋、房型共用）。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogNode {
    /// 编号。
    pub id: i64,
    /// 名称。
    pub name: String,
    /// 英文名称。
    pub name_en: Option<String>,
    /// 上级编号（楼栋所属校区）。
    pub parent_id: Option<i64>,
}

/// 一节课的时间段。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseUnit {
    /// 节次序号。
    pub index: u8,
    /// 节次名称。
    pub name: String,
    /// 时段（上午 / 下午 / 晚上）。
    pub day_part: Option<String>,
    /// 起始时间（`HH:MM`）。
    pub start_time: Option<String>,
    /// 结束时间（`HH:MM`）。
    pub end_time: Option<String>,
}

/// 教室查询可选条件。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassroomCatalog {
    /// 校区。
    pub campuses: Vec<CatalogNode>,
    /// 楼栋。
    pub buildings: Vec<CatalogNode>,
    /// 房型。
    pub room_types: Vec<CatalogNode>,
    /// 楼层。
    pub floors: Vec<i32>,
    /// 节次时间表。
    pub units: Vec<CourseUnit>,
}

impl ClassroomCatalog {
    /// 按名称子串查找楼栋编号（大小写不敏感；`campus` 给出时只在该校区内找）。
    pub fn building_ids_by_name(&self, needle: &str, campus: Option<i64>) -> Vec<i64> {
        let needle = needle.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        self.buildings
            .iter()
            .filter(|building| {
                campus.is_none_or(|campus_id| building.parent_id == Some(campus_id))
                    && (building.name.to_lowercase().contains(&needle)
                        || building
                            .name_en
                            .as_deref()
                            .is_some_and(|name| name.to_lowercase().contains(&needle)))
            })
            .map(|building| building.id)
            .collect()
    }
}

/// 教室的一段时间占用。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomOccupation {
    /// 活动编号。
    pub activity_id: Option<i64>,
    /// 活动类型（上课、考试、会议等）。
    pub activity_type: Option<String>,
    /// 活动名称（通常是课程名）。
    pub activity_name: Option<String>,
    /// 日期（`YYYY-MM-DD`）。
    pub date: Option<String>,
    /// 开始时间（`HH:MM`）。
    pub start_time: Option<String>,
    /// 结束时间（`HH:MM`）。
    pub end_time: Option<String>,
    /// 教师。
    pub teacher: Option<String>,
}

/// 一间教室在查询当天的状态。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Classroom {
    /// 教室编号。
    pub id: i64,
    /// 教室代码。
    pub code: String,
    /// 中文名称。
    pub name: String,
    /// 英文名称。
    pub name_en: Option<String>,
    /// 所属楼栋编号。
    pub building_id: Option<i64>,
    /// 所属校区名称。
    pub campus: Option<String>,
    /// 当天占用列表；为空即整天空闲。
    pub occupations: Vec<RoomOccupation>,
}

impl Classroom {
    /// 当天是否整天空闲。
    pub fn is_free(&self) -> bool {
        self.occupations.is_empty()
    }
}

/// 教室查询条件。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassroomQuery {
    /// 查询日期（`YYYY-MM-DD`）。
    pub date: String,
    /// 校区编号。
    pub campus_id: Option<i64>,
    /// 楼栋编号（多选）。
    pub building_ids: Vec<i64>,
    /// 房型编号（多选）。
    pub room_type_ids: Vec<i64>,
    /// 楼层（多选）。
    pub floors: Vec<i32>,
    /// 最小座位数。
    pub min_seats: Option<u32>,
    /// 最大座位数。
    pub max_seats: Option<u32>,
    /// 页码（从 1 开始）。
    pub page: u32,
    /// 每页条数。
    pub page_size: u32,
}

impl ClassroomQuery {
    /// 以日期创建查询，页码从 1 开始、每页 44 条。
    pub fn new(date: impl Into<String>) -> Self {
        Self {
            date: date.into(),
            campus_id: None,
            building_ids: Vec::new(),
            room_type_ids: Vec::new(),
            floors: Vec::new(),
            min_seats: None,
            max_seats: None,
            page: 1,
            page_size: DEFAULT_CLASSROOM_PAGE_SIZE,
        }
    }

    fn validate(&self) -> Result<(), CasError> {
        if !is_iso_date(&self.date) {
            return Err(CasError::InvalidInput(format!(
                "日期必须是 YYYY-MM-DD：{}",
                self.date
            )));
        }
        if self.page == 0 {
            return Err(CasError::InvalidInput("页码必须从 1 开始".into()));
        }
        if self.page_size == 0 || self.page_size > MAX_CLASSROOM_PAGE_SIZE {
            return Err(CasError::InvalidInput(format!(
                "每页条数必须在 1 到 {MAX_CLASSROOM_PAGE_SIZE} 之间"
            )));
        }
        if let (Some(min), Some(max)) = (self.min_seats, self.max_seats)
            && min > max
        {
            return Err(CasError::InvalidInput(
                "最小座位数不能大于最大座位数".into(),
            ));
        }
        Ok(())
    }

    fn body(&self) -> Value {
        json!({
            "currentPage": self.page,
            "pageSize": self.page_size,
            "campusAssoc": self.campus_id,
            "buildingIds": self.building_ids,
            "roomTypeIds": self.room_type_ids,
            "floors": self.floors,
            "minSeat": self.min_seats.map(|seats| seats.to_string()),
            "maxSeat": self.max_seats.map(|seats| seats.to_string()),
            "date": self.date,
        })
    }
}

/// 单页查询结果。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassroomPage {
    /// 本页教室。
    pub items: Vec<Classroom>,
    /// 页码。
    pub page: u32,
    /// 每页条数。
    pub page_size: u32,
    /// 总条数。
    pub total_items: u32,
    /// 总页数。
    pub total_pages: u32,
}

impl EasClient {
    /// 查询教室查询的可选条件（校区、楼栋、房型、楼层、节次）。
    ///
    /// # Errors
    ///
    /// 令牌不可用、网络失败或响应结构异常时返回错误。
    pub async fn classroom_catalog(&self) -> Result<ClassroomCatalog, CasError> {
        let (campuses, room_types, floors, units) = tokio::join!(
            self.get("/eams-micro-server/api/v1/room/place/campus", &[]),
            self.get("/eams-micro-server/api/v1/room/place/roomTypes", &[]),
            self.get("/eams-micro-server/api/v1/room/place/floors", &[]),
            self.get("/eams-micro-server/api/v1/room/system/course-units", &[]),
        );
        let campuses = parse_nodes(campuses?);
        // 楼栋接口必须带 campusAssoc，否则服务端返回 500。
        let mut buildings = Vec::new();
        for campus in &campuses {
            let assoc = campus.id.to_string();
            let nodes = self
                .get(
                    "/eams-micro-server/api/v1/room/place/building",
                    &[("campusAssoc", assoc.as_str())],
                )
                .await?;
            buildings.extend(parse_nodes(nodes));
        }
        Ok(ClassroomCatalog {
            campuses,
            buildings,
            room_types: parse_nodes(room_types?),
            floors: parse_floors(floors?),
            units: parse_units(units?),
        })
    }

    /// 查询单页教室占用。
    ///
    /// # Errors
    ///
    /// 条件不合法时返回 [`CasError::InvalidInput`]；令牌不可用、网络失败或
    /// 响应结构异常时返回对应错误。
    pub async fn classroom_occupancies(
        &self,
        query: &ClassroomQuery,
    ) -> Result<ClassroomPage, CasError> {
        query.validate()?;
        let result = self
            .post("/eams-micro-server/api/v1/room/place/rooms", &query.body())
            .await?;
        Ok(parse_classroom_page(&result, query.page, query.page_size))
    }

    /// 抓取全部页（最多 [`MAX_CLASSROOM_PAGES`] 页，4 路并发），按页序合并去重。
    ///
    /// 教室总数超过 `MAX_CLASSROOM_PAGES × page_size` 时自动放大每页条数
    /// （上限 [`MAX_CLASSROOM_PAGE_SIZE`]），仍然放不下才报错，不静默截断。
    ///
    /// # Errors
    ///
    /// 条件不合法、教室数量超过单次抓取上限或任一页失败时返回对应错误。
    pub async fn classroom_occupancies_all(
        &self,
        query: &ClassroomQuery,
    ) -> Result<Vec<Classroom>, CasError> {
        let mut query = query.clone();
        query.page = 1;
        let mut first = self.classroom_occupancies(&query).await?;
        if first.total_pages > MAX_CLASSROOM_PAGES {
            let needed = first
                .total_items
                .div_ceil(MAX_CLASSROOM_PAGES)
                .max(query.page_size);
            if needed > MAX_CLASSROOM_PAGE_SIZE {
                return Err(CasError::InvalidInput(format!(
                    "教室数量 {} 超过单次抓取上限（{MAX_CLASSROOM_PAGES} 页 × {MAX_CLASSROOM_PAGE_SIZE} 条）",
                    first.total_items
                )));
            }
            query.page_size = needed;
            first = self.classroom_occupancies(&query).await?;
        }
        let total_pages = first.total_pages.max(1);
        let mut pages = vec![(first.page, first.items)];
        if total_pages <= 1 {
            return Ok(pages.pop().map(|(_, items)| items).unwrap_or_default());
        }

        let mut pending: JoinSet<Result<ClassroomPage, CasError>> = JoinSet::new();
        let mut next = 2u32;
        while next <= total_pages || !pending.is_empty() {
            while pending.len() < PAGE_CONCURRENCY && next <= total_pages {
                let mut request = query.clone();
                request.page = next;
                let client = self.clone();
                pending.spawn(async move { client.classroom_occupancies(&request).await });
                next += 1;
            }
            let Some(joined) = pending.join_next().await else {
                break;
            };
            let page = match joined {
                Ok(result) => result?,
                Err(error) => {
                    return Err(CasError::Transport(format!("教室查询任务失败：{error}")));
                }
            };
            pages.push((page.page, page.items));
        }

        pages.sort_by_key(|(page, _)| *page);
        let mut seen = std::collections::HashSet::new();
        let mut items = Vec::new();
        for (_, page_items) in pages {
            for classroom in page_items {
                if seen.insert(classroom.id) {
                    items.push(classroom);
                }
            }
        }
        Ok(items)
    }

    /// 查询教室并按需过滤：`free_only` 只保留当天整天空闲的教室（自动抓取全部页），
    /// `all` 抓取全部页；两者都为 false 时只取单页。返回的 `total_items` 是过滤后的条数。
    ///
    /// # Errors
    ///
    /// 条件不合法、教室数量超过单次抓取上限或任一页失败时返回对应错误。
    pub async fn classroom_search(
        &self,
        query: &ClassroomQuery,
        free_only: bool,
        all: bool,
    ) -> Result<ClassroomPage, CasError> {
        if !free_only && !all {
            return self.classroom_occupancies(query).await;
        }
        let mut items = self.classroom_occupancies_all(query).await?;
        if free_only {
            items.retain(Classroom::is_free);
        }
        let total_items = u32::try_from(items.len()).unwrap_or(u32::MAX);
        Ok(ClassroomPage {
            items,
            page: 1,
            page_size: query.page_size,
            total_items,
            total_pages: 1,
        })
    }
}

fn is_iso_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

fn parse_nodes(value: Value) -> Vec<CatalogNode> {
    value
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|raw| {
            let id = integer_of(raw.get("id"))?;
            Some(CatalogNode {
                id,
                name: text_of(raw.get("nameZh"))
                    .or_else(|| text_of(raw.get("name")))
                    .unwrap_or_else(|| id.to_string()),
                name_en: text_of(raw.get("nameEn")),
                parent_id: integer_of(
                    raw.get("campusAssoc")
                        .or_else(|| raw.get("parentId"))
                        .or_else(|| raw.get("campus")),
                ),
            })
        })
        .collect()
}

fn parse_floors(value: Value) -> Vec<i32> {
    let mut floors: Vec<i32> = value
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|raw| integer_of(Some(raw)).and_then(|floor| i32::try_from(floor).ok()))
        .collect();
    floors.sort_unstable();
    floors.dedup();
    floors
}

fn parse_units(value: Value) -> Vec<CourseUnit> {
    let mut units: Vec<CourseUnit> = value
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|raw| {
            let index = integer_of(
                raw.get("indexNo")
                    .or_else(|| raw.get("index"))
                    .or_else(|| raw.get("no")),
            )
            .and_then(|index| u8::try_from(index).ok())?;
            Some(CourseUnit {
                index,
                name: text_of(raw.get("nameZh"))
                    .or_else(|| text_of(raw.get("name")))
                    .unwrap_or_else(|| format!("第 {index} 节")),
                day_part: text_of(raw.get("dayPart")).or_else(|| text_of(raw.get("period"))),
                start_time: clock_of(raw.get("startTime")),
                end_time: clock_of(raw.get("endTime")),
            })
        })
        .collect();
    units.sort_by_key(|unit| unit.index);
    units
}

/// 教务把节次时间写成 `1955`（19:55）这样的整数，也见过 `"19:55"` 字符串。
fn clock_of(value: Option<&Value>) -> Option<String> {
    crate::eas::time_of(value)
}

fn parse_classroom_page(result: &Value, page: u32, page_size: u32) -> ClassroomPage {
    let meta = result.get("page").or_else(|| result.get("_page_"));
    let total_items = integer_of(meta.and_then(|meta| meta.get("totalRows")))
        .or_else(|| integer_of(result.get("totalRows")))
        .and_then(|total| u32::try_from(total).ok())
        .unwrap_or_default();
    let total_pages = integer_of(meta.and_then(|meta| meta.get("totalPages")))
        .and_then(|total| u32::try_from(total).ok())
        .unwrap_or_else(|| total_items.div_ceil(page_size));
    let items = result
        .get("data")
        .or_else(|| result.get("records"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(parse_classroom)
        .collect();
    ClassroomPage {
        items,
        page,
        page_size,
        total_items,
        total_pages,
    }
}

fn parse_classroom(raw: &Value) -> Option<Classroom> {
    let id = integer_of(raw.get("id"))?;
    let name = text_of(raw.get("nameZh"))
        .or_else(|| text_of(raw.get("name")))
        .unwrap_or_else(|| format!("教室 {id}"));
    let occupations = raw
        .get("roomOccupationInfoVms")
        .or_else(|| raw.get("occupations"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(parse_occupation)
        .collect();
    Some(Classroom {
        id,
        code: text_of(raw.get("code")).unwrap_or_default(),
        name,
        name_en: text_of(raw.get("nameEn")),
        building_id: integer_of(raw.get("buildingId")),
        campus: text_of(raw.get("campusNameZh")).or_else(|| text_of(raw.get("campusName"))),
        occupations,
    })
}

fn parse_occupation(raw: &Value) -> Option<RoomOccupation> {
    let activity_name = text_of(raw.get("activityName"))
        .or_else(|| text_of(raw.get("activityNameEn")))
        .or_else(|| text_of(raw.get("name")));
    let date = text_of(raw.get("date"));
    if activity_name.is_none() && date.is_none() {
        return None;
    }
    Some(RoomOccupation {
        activity_id: integer_of(raw.get("activityId")),
        activity_type: text_of(raw.get("activityType")),
        activity_name,
        date,
        start_time: crate::eas::time_of(raw.get("startTime")),
        end_time: crate::eas::time_of(raw.get("endTime")),
        teacher: text_of(raw.get("teacherName")).or_else(|| text_of(raw.get("teacherNameEn"))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_validates_date_and_pages() {
        let mut query = ClassroomQuery::new("2026-12-15");
        assert!(query.validate().is_ok());
        query.date = "2026/12/15".into();
        assert!(matches!(query.validate(), Err(CasError::InvalidInput(_))));
        query.date = "2026-12-15".into();
        query.page = 0;
        assert!(matches!(query.validate(), Err(CasError::InvalidInput(_))));
        query.page = 1;
        query.page_size = MAX_CLASSROOM_PAGE_SIZE + 1;
        assert!(matches!(query.validate(), Err(CasError::InvalidInput(_))));
        query.page_size = 44;
        query.min_seats = Some(60);
        query.max_seats = Some(30);
        assert!(matches!(query.validate(), Err(CasError::InvalidInput(_))));
    }

    #[test]
    fn body_uses_camel_case_and_string_seats() {
        let mut query = ClassroomQuery::new("2026-12-15");
        query.campus_id = Some(1);
        query.building_ids = vec![11, 12];
        query.floors = vec![2, 3];
        query.min_seats = Some(40);
        query.max_seats = Some(80);
        let body = query.body();
        assert_eq!(body["currentPage"], 1);
        assert_eq!(body["pageSize"], 44);
        assert_eq!(body["campusAssoc"], 1);
        assert_eq!(body["buildingIds"], json!([11, 12]));
        assert_eq!(body["floors"], json!([2, 3]));
        assert_eq!(body["minSeat"], "40");
        assert_eq!(body["maxSeat"], "80");
        assert_eq!(body["date"], "2026-12-15");
    }

    #[test]
    fn parses_page_and_occupations() {
        let result = json!({
            "page": { "currentPage": 1, "rowsPerPage": 44, "totalRows": 90, "totalPages": 3 },
            "data": [{
                "id": 501,
                "code": "N1-201",
                "nameZh": "南1-201",
                "buildingId": 11,
                "campusNameZh": "主校区",
                "roomOccupationInfoVms": [
                    {
                        "activityId": 7,
                        "activityType": { "nameZh": "上课" },
                        "activityName": "高等数学",
                        "date": "2026-12-15",
                        "startTime": "08:00",
                        "endTime": "09:40",
                        "teacherName": "张老师"
                    }
                ]
            }, {
                "id": 502,
                "nameZh": "南1-202",
                "roomOccupationInfoVms": []
            }]
        });
        let page = parse_classroom_page(&result, 1, 44);
        assert_eq!(page.total_items, 90);
        assert_eq!(page.total_pages, 3);
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].name, "南1-201");
        assert_eq!(page.items[0].occupations.len(), 1);
        assert_eq!(
            page.items[0].occupations[0].activity_name.as_deref(),
            Some("高等数学")
        );
        assert_eq!(
            page.items[0].occupations[0].activity_type.as_deref(),
            Some("上课")
        );
        assert!(page.items[1].is_free());
    }

    #[test]
    fn parses_catalog_pieces() {
        let campuses = parse_nodes(json!([
            { "id": 1, "nameZh": "主校区", "enabled": true },
            { "id": 2, "nameZh": "南校区" }
        ]));
        assert_eq!(campuses.len(), 2);
        assert_eq!(campuses[0].name, "主校区");

        let buildings = parse_nodes(json!([
            { "id": 11, "nameZh": "南1", "campusAssoc": 1 }
        ]));
        assert_eq!(buildings[0].parent_id, Some(1));

        assert_eq!(parse_floors(json!([3, 1, 2, 1])), vec![1, 2, 3]);

        let units = parse_units(json!([
            { "indexNo": 2, "nameZh": "第2节", "dayPart": "MORNING", "startTime": 900, "endTime": 1040 },
            { "indexNo": 1, "nameZh": "第1节", "startTime": "08:00", "endTime": "08:45" }
        ]));
        assert_eq!(units.len(), 2);
        assert_eq!(units[0].index, 1);
        assert_eq!(units[0].start_time.as_deref(), Some("08:00"));
        assert_eq!(units[1].start_time.as_deref(), Some("09:00"));
        assert_eq!(units[1].end_time.as_deref(), Some("10:40"));
    }

    #[test]
    fn parse_page_reads_underscore_page_meta() {
        let raw = json!({
            "data": [{ "id": 1, "code": "011401", "nameZh": "建材实验室", "buildingId": 368 }],
            "_page_": { "currentPage": 1, "rowsInPage": 1, "rowsPerPage": 5, "totalPages": 208, "totalRows": 1040 }
        });
        let page = parse_classroom_page(&raw, 1, 5);
        assert_eq!(page.total_items, 1040);
        assert_eq!(page.total_pages, 208);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].code, "011401");
    }

    #[test]
    fn clock_of_handles_minutes_and_text() {
        assert_eq!(clock_of(Some(&json!(1955))).as_deref(), Some("19:55"));
        assert_eq!(clock_of(Some(&json!("08:05"))).as_deref(), Some("08:05"));
        assert_eq!(clock_of(Some(&json!(9999))), None);
    }

    #[test]
    fn building_ids_by_name_matches_substring() {
        let catalog = ClassroomCatalog {
            campuses: Vec::new(),
            buildings: vec![
                CatalogNode {
                    id: 12,
                    name: "南1".into(),
                    name_en: None,
                    parent_id: Some(2),
                },
                CatalogNode {
                    id: 11,
                    name: "南2".into(),
                    name_en: None,
                    parent_id: Some(2),
                },
                CatalogNode {
                    id: 21,
                    name: "北1".into(),
                    name_en: None,
                    parent_id: Some(1),
                },
            ],
            room_types: Vec::new(),
            floors: Vec::new(),
            units: Vec::new(),
        };
        assert_eq!(catalog.building_ids_by_name("南1", None), vec![12]);
        assert_eq!(catalog.building_ids_by_name("南", Some(2)), vec![12, 11]);
        assert!(catalog.building_ids_by_name("南1", Some(1)).is_empty());
        assert!(catalog.building_ids_by_name("  ", None).is_empty());
    }
}
