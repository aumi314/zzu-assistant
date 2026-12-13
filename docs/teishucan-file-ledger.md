# TeishuCan 逐文件台账

生成方式：`find . -name '*.kt' -o -name '*.swift'` + `wc -l`，路径为仓库相对路径。

合计 **307 个源文件**、**48,445 行**（Kotlin 45,078 行 + Swift 3,367 行）。


## 按源集汇总

| 源集 | 文件数 | 行数 |
|---|---:|---:|
| `androidApp/src` | 2 | 141 |
| `baselineprofile/src` | 1 | 24 |
| `buildSrc/src` | 1 | 102 |
| `composeApp/src` | 288 | 44,808 |
| `desktopApp/src` | 1 | 3 |
| `swift` | 14 | 3,367 |

## 全量清单


### `androidApp/src`（2 文件 / 141 行）

| 文件 | 行数 | 读取 |
|---|---:|---|
| `androidApp/src/main/java/com/illustar0/teishucan/MainActivity.kt` | 102 | s1-platform |
| `androidApp/src/main/java/com/illustar0/teishucan/TeishuCanApplication.kt` | 39 | s1-platform |

### `baselineprofile/src`（1 文件 / 24 行）

| 文件 | 行数 | 读取 |
|---|---:|---|
| `baselineprofile/src/main/java/com/illustar0/teishucan/baselineprofile/BaselineProfileGenerator.kt` | 24 | s6-swift |

### `buildSrc/src`（1 文件 / 102 行）

| 文件 | 行数 | 读取 |
|---|---:|---|
| `buildSrc/src/main/kotlin/ProjectVersioning.kt` | 102 | s6-swift |

### `composeApp/src`（288 文件 / 44,808 行）

| 文件 | 行数 | 读取 |
|---|---:|---|
| `composeApp/src/androidHostTest/kotlin/com/illustar0/teishucan/data/TestFileSystem.android.kt` | 8 | s5-quality |
| `composeApp/src/androidHostTest/kotlin/com/illustar0/teishucan/widget/ClassWidgetsTest.kt` | 77 | s5-quality |
| `composeApp/src/androidHostTest/kotlin/com/illustar0/teishucan/widget/NextClassTimeWidgetTest.kt` | 105 | s5-quality |
| `composeApp/src/androidHostTest/kotlin/com/illustar0/teishucan/widget/NextClassWidgetTest.kt` | 50 | s5-quality |
| `composeApp/src/androidHostTest/kotlin/com/illustar0/teishucan/widget/TodayClassesWidgetTest.kt` | 86 | s5-quality |
| `composeApp/src/androidHostTest/kotlin/com/illustar0/teishucan/widget/WidgetPartsTest.kt` | 71 | s5-quality |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/data/EncryptedSessionStore.kt` | 91 | s2-data/s3-domain |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/di/AndroidAppGraph.kt` | 104 | s2-data/s3-domain |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/platform/AndroidActivityHolder.kt` | 81 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/platform/AndroidApkInstaller.kt` | 101 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/platform/AndroidAppShortcuts.kt` | 116 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/platform/AndroidDiagnosticsBackend.kt` | 19 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/platform/AndroidDocumentExporter.kt` | 37 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/platform/AndroidPlatformEnvironment.kt` | 45 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/platform/AndroidSystemCalendarGateway.kt` | 371 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/platform/AndroidSystemPasswordManager.kt` | 68 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/platform/AppLaunchIntents.kt` | 51 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/platform/PlatformAppUi.android.kt` | 76 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/platform/PlatformCapabilities.android.kt` | 38 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/platform/PlatformDateTimeFormat.android.kt` | 56 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/platform/PlatformUiFeedback.android.kt` | 25 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/reminder/AndroidClassReminderEngine.kt` | 135 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/reminder/ClassReminderNotifications.kt` | 111 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/reminder/ClassReminderReceiver.kt` | 65 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/ui/component/CustomTabsUriHandler.kt` | 31 | s4-ui |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/widget/ClassWidget.kt` | 132 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/widget/ClassWidgetRefreshReceiver.kt` | 48 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/widget/ClassWidgets.kt` | 311 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/widget/NextClassTimeWidget.kt` | 277 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/widget/NextClassWidget.kt` | 226 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/widget/PeriodStrip.kt` | 156 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/widget/TodayClassesWidget.kt` | 408 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/widget/WidgetParts.kt` | 169 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/widget/WidgetPreview.kt` | 129 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/widget/WidgetText.kt` | 61 | s1-platform |
| `composeApp/src/androidMain/kotlin/com/illustar0/teishucan/widget/WidgetTheme.kt` | 77 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/concurrency/ForegroundFlows.kt` | 17 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/concurrency/PendingFailure.kt` | 38 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/concurrency/PlatformLock.kt` | 17 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/concurrency/RefreshQueue.kt` | 58 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/concurrency/RefreshTracker.kt` | 33 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/AppLogRepository.kt` | 360 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/AppPreferencesRepository.kt` | 72 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/AppUpdateRepository.kt` | 351 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/CampusCardRepository.kt` | 72 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/CampusRefresher.kt` | 133 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/CampusServiceRepository.kt` | 39 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/CampusTime.kt` | 58 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/ClassroomRepository.kt` | 375 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/ElectricityRepository.kt` | 187 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/GithubPackageUpdateEngine.kt` | 306 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/GithubReleaseSource.kt` | 111 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/JsonDataStore.kt` | 170 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/OfflineCacheRepository.kt` | 73 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/PortraitRepository.kt` | 68 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/SessionStore.kt` | 38 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/SnapshotStore.kt` | 189 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/SystemCalendarGateway.kt` | 92 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/ThemeRepository.kt` | 32 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/TimetableCalendarRepository.kt` | 94 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/TimetableExportSettingsRepository.kt` | 46 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/TimetableRepository.kt` | 367 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/ZzuClients.kt` | 107 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/ZzuSession.kt` | 442 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/data/migration/StoredFileMigration.kt` | 163 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/di/SharedAppGraph.kt` | 87 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/Account.kt` | 27 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/AppDeepLink.kt` | 70 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/AppPreferences.kt` | 70 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/AppUpdate.kt` | 131 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/CalendarMonthGrid.kt` | 35 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/CampusRequestException.kt` | 10 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/CampusService.kt` | 23 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/ClassAgenda.kt` | 188 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/ClassReminder.kt` | 115 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/Classroom.kt` | 413 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/ClassroomBuildingPreferences.kt` | 230 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/ClassroomFormatting.kt` | 133 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/ConflictChoice.kt` | 40 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/Electricity.kt` | 32 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/PrivacyMask.kt` | 128 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/Student.kt` | 8 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/ThemeSettings.kt` | 113 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/Timetable.kt` | 330 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/TimetableDisguise.kt` | 415 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/TimetableExport.kt` | 122 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/domain/TimetableTerms.kt` | 34 | s2-data/s3-domain |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/platform/DiagnosticsBackend.kt` | 6 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/platform/DocumentExporter.kt` | 38 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/platform/ImageDecoding.kt` | 15 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/platform/NaturalCollation.kt` | 9 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/platform/PlatformAppUi.kt` | 16 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/platform/PlatformCapabilities.kt` | 26 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/platform/PlatformDateTimeFormat.kt` | 17 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/platform/PlatformEnvironment.kt` | 25 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/platform/PlatformFeature.kt` | 12 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/platform/PlatformUiFeedback.kt` | 20 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/platform/SystemPasswordManager.kt` | 31 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/platform/UpdateEngine.kt` | 47 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/reminder/AppleNotificationCenter.kt` | 91 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/reminder/ClassReminderEngine.kt` | 38 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/reminder/ClassReminders.kt` | 147 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/reminder/LocalNotificationReminderEngine.kt` | 57 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/AppViewModel.kt` | 29 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/MainViewModel.kt` | 76 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/TeishuCanApp.kt` | 758 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/classrooms/AvailableClassroomsPage.kt` | 435 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/classrooms/AvailableClassroomsViewModel.kt` | 750 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/classrooms/ClassroomBrowser.kt` | 902 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/classrooms/ClassroomBuildingEditorSheet.kt` | 653 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/classrooms/ClassroomDetailSheet.kt` | 394 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/classrooms/ClassroomFilterSheet.kt` | 854 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/classrooms/ClassroomFloatingHeader.kt` | 496 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/ActionOutcome.kt` | 31 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/DateTimeFormat.kt` | 44 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/EnergyFormat.kt` | 58 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/FailureToasts.kt` | 85 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/MonthCalendar.kt` | 351 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/PageTopAppBar.kt` | 115 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/PendingUrl.kt` | 71 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/PeriodStrip.kt` | 99 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/RefreshContainer.kt` | 38 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/SearchBarParts.kt` | 111 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/SeedColorPicker.kt` | 120 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/Sheet.kt` | 385 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/Timetable.kt` | 837 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/ToastHost.kt` | 93 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/WideWindow.kt` | 19 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/YuanFormat.kt` | 105 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/animation/CalmMotion.kt` | 15 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/animation/DampedDragAnimation.kt` | 218 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/animation/FrameTransition.kt` | 75 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/animation/InteractiveHighlight.kt` | 119 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/effect/BgEffectBackground.kt` | 90 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/effect/BgEffectConfig.kt` | 139 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/effect/BgEffectModifier.kt` | 197 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/effect/BgEffectPainter.kt` | 188 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/effect/DeviceType.kt` | 10 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/effect/OS2BgFrag.kt` | 95 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/effect/OS3BgFrag.kt` | 92 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/liquid/CombinedBackdrop.kt` | 47 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/liquid/InnerShadow.kt` | 163 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/liquid/Lens.kt` | 233 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/liquid/LiquidGlassNavigationBar.kt` | 650 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/liquid/Vibrancy.kt` | 19 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/predictiveback/AospNavTransition.kt` | 262 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/predictiveback/ClassicNavTransition.kt` | 64 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/predictiveback/NavTransitionEasing.kt` | 32 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/predictiveback/NavTransitionGeometry.kt` | 20 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/predictiveback/NoPredictiveBackTransition.kt` | 116 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/predictiveback/PredictiveBackNavTransition.kt` | 20 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/component/predictiveback/ScaleNavTransition.kt` | 126 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/home/CampusCardRechargeSheet.kt` | 236 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/home/CampusCardRechargeViewModel.kt` | 104 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/home/HomePage.kt` | 796 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/home/HomeViewModel.kt` | 161 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/services/ServiceGroup.kt` | 327 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/services/ServicesPage.kt` | 261 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/services/ServicesViewModel.kt` | 116 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/services/UndergradEasPage.kt` | 97 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/AboutPage.kt` | 732 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/AboutViewModel.kt` | 172 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/AccountViewModel.kt` | 290 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/AppLanguage.kt` | 25 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/ClassReminderSettingsPage.kt` | 208 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/ClassReminderViewModel.kt` | 92 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/ElectricitySettingsPage.kt` | 221 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/ElectricityViewModel.kt` | 212 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/LabSettingsPage.kt` | 288 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/LoginSheet.kt` | 413 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/MeterEditorSheet.kt` | 625 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/OpenSourceLicensesPage.kt` | 320 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/PasswordMask.kt` | 9 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/ReleaseNotes.kt` | 261 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/SettingsPage.kt` | 1060 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/SettingsViewModel.kt` | 83 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/settings/ThemeSettingsPage.kt` | 551 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/theme/Blur.kt` | 66 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/theme/Motion.kt` | 14 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/theme/Spacing.kt` | 15 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/theme/Theme.kt` | 93 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/timetable/EntryDetailSheet.kt` | 525 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/timetable/TimetableExportSheet.kt` | 551 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/timetable/TimetablePage.kt` | 707 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/timetable/TimetableViewModel.kt` | 637 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/ui/timetable/WeekPickerSheet.kt` | 213 | s4-ui |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/widget/ClassWidgetSnapshot.kt` | 154 | s1-platform |
| `composeApp/src/commonMain/kotlin/com/illustar0/teishucan/widget/WidgetKitClassWidgets.kt` | 133 | s1-platform |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/concurrency/ForegroundFlowsTest.kt` | 43 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/concurrency/PendingFailureTest.kt` | 46 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/concurrency/RefreshQueueTest.kt` | 59 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/concurrency/RefreshTrackerTest.kt` | 58 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/AppLogRepositoryTest.kt` | 350 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/AppPreferencesStorageTest.kt` | 83 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/AppUpdateRepositoryTest.kt` | 436 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/CampusFailureSeverityTest.kt` | 63 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/CampusTimeTicksTest.kt` | 93 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/CasDeviceIdTest.kt` | 11 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/ClassroomRepositoryLogicTest.kt` | 376 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/GithubPackageUpdateEngineTest.kt` | 232 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/GithubReleaseSourceTest.kt` | 159 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/LocationParentTest.kt` | 29 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/RefreshSourceTest.kt` | 168 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/SnapshotStoreTest.kt` | 156 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/StoredFormatTest.kt` | 234 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/TestFileSystem.kt` | 8 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/ThemeSettingsStorageTest.kt` | 76 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/TimetableCalendarTest.kt` | 125 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/TimetableMappingTest.kt` | 333 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/data/migration/StoredFileMigrationTest.kt` | 396 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/domain/AppDeepLinkTest.kt` | 47 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/domain/AppUpdatePolicyTest.kt` | 80 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/domain/ClassAgendaTest.kt` | 294 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/domain/ClassReminderTest.kt` | 178 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/domain/ClassroomBuildingPreferencesTest.kt` | 322 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/domain/ClassroomFilterTest.kt` | 440 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/domain/ConflictChoiceTest.kt` | 103 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/domain/PrivacyMaskTest.kt` | 150 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/domain/StartDestinationUrlTest.kt` | 22 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/domain/ThemeSettingsTest.kt` | 77 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/domain/TimetableDisguiseTest.kt` | 145 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/domain/TimetableExportTest.kt` | 119 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/domain/TimetablePeriodsTest.kt` | 126 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/domain/TimetableTermFilterTest.kt` | 66 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/reminder/LocalNotificationReminderEngineTest.kt` | 167 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/StartupStateTest.kt` | 123 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/classrooms/ClassroomDatePagerTest.kt` | 48 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/classrooms/ClassroomDayProjectionTest.kt` | 285 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/classrooms/ClassroomLoadCommandsTest.kt` | 48 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/classrooms/ClassroomLoadCoordinatorTest.kt` | 229 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/component/EnergyFormatTest.kt` | 27 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/component/RestackTest.kt` | 55 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/component/TimetableLayoutTest.kt` | 299 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/component/YuanFormatTest.kt` | 72 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/component/liquid/LensTest.kt` | 27 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/services/ServiceSearchTest.kt` | 122 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/settings/AboutViewModelTest.kt` | 163 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/settings/AppLanguageTest.kt` | 33 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/settings/ReleaseNotesTest.kt` | 76 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/settings/SettingsAvatarTest.kt` | 16 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/timetable/ConflictBlockTest.kt` | 46 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/ui/timetable/WeekPickerTest.kt` | 56 | s5-quality |
| `composeApp/src/commonTest/kotlin/com/illustar0/teishucan/widget/ClassWidgetSnapshotTest.kt` | 203 | s5-quality |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/MainViewController.kt` | 163 | lead |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/concurrency/PlatformLock.ios.kt` | 16 | s2-data/s3-domain |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/data/KeychainSessionStore.kt` | 166 | s2-data/s3-domain |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/di/IosAppGraph.kt` | 76 | s2-data/s3-domain |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/platform/EventKitCalendarGateway.kt` | 273 | s1-platform |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/platform/FirebaseDiagnosticsBackend.kt` | 40 | s1-platform |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/platform/FoundationData.kt` | 18 | s1-platform |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/platform/IosDocumentExporter.kt` | 29 | s1-platform |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/platform/IosPlatformEnvironment.kt` | 101 | s1-platform |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/platform/NaturalCollation.ios.kt` | 24 | s1-platform |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/platform/PlatformAppUi.ios.kt` | 81 | s1-platform |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/platform/PlatformCapabilities.ios.kt` | 31 | s1-platform |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/platform/PlatformDateTimeFormat.ios.kt` | 78 | s1-platform |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/platform/PlatformUiFeedback.ios.kt` | 13 | s1-platform |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/platform/UIKitWindows.kt` | 18 | s1-platform |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/reminder/ClassReminderNotificationDelegate.kt` | 74 | s1-platform |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/reminder/IosNotificationCenter.kt` | 99 | s1-platform |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/ui/component/SafariUriHandler.kt` | 22 | s4-ui |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/widget/AppGroupWidgetSnapshotStorage.kt` | 56 | s1-platform |
| `composeApp/src/iosMain/kotlin/com/illustar0/teishucan/widget/IosAppGroup.kt` | 331 | s1-platform |
| `composeApp/src/iosTest/kotlin/com/illustar0/teishucan/IosThemeStyleTest.kt` | 28 | s5-quality |
| `composeApp/src/iosTest/kotlin/com/illustar0/teishucan/data/TestFileSystem.ios.kt` | 8 | s5-quality |
| `composeApp/src/iosTest/kotlin/com/illustar0/teishucan/widget/IosAppGroupTest.kt` | 250 | s5-quality |
| `composeApp/src/jvmAndAndroidMain/kotlin/com/illustar0/teishucan/concurrency/PlatformLock.jvmAndAndroid.kt` | 15 | s2-data/s3-domain |
| `composeApp/src/jvmAndAndroidMain/kotlin/com/illustar0/teishucan/platform/NaturalCollation.jvmAndAndroid.kt` | 15 | s1-platform |
| `composeApp/src/jvmAndAndroidMain/kotlin/com/illustar0/teishucan/platform/ThreadCrashHook.kt` | 15 | s1-platform |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/DesktopApplication.kt` | 244 | lead |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/data/InMemorySessionStore.kt` | 17 | s2-data/s3-domain |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/data/MacKeychainSessionStore.kt` | 35 | s2-data/s3-domain |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/di/JvmAppGraph.kt` | 131 | s2-data/s3-domain |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/platform/JvmDocumentExporter.kt` | 27 | s1-platform |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/platform/JvmPlatformEnvironment.kt` | 84 | s1-platform |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/platform/MacKeychainItem.kt` | 206 | s1-platform |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/platform/NucleusUpdateEngine.kt` | 261 | s1-platform |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/platform/PlatformAppUi.jvm.kt` | 46 | s1-platform |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/platform/PlatformCapabilities.jvm.kt` | 30 | s1-platform |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/platform/PlatformDateTimeFormat.jvm.kt` | 52 | s1-platform |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/platform/PlatformUiFeedback.jvm.kt` | 14 | s1-platform |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/reminder/MacClassReminderNotificationDelegate.kt` | 52 | s1-platform |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/reminder/MacNotificationCenter.kt` | 92 | s1-platform |
| `composeApp/src/jvmMain/kotlin/com/illustar0/teishucan/widget/MacWidgetSnapshotStorage.kt` | 38 | s1-platform |
| `composeApp/src/jvmTest/kotlin/com/illustar0/teishucan/data/TestFileSystem.jvm.kt` | 8 | s5-quality |
| `composeApp/src/jvmTest/kotlin/com/illustar0/teishucan/platform/MacKeychainItemTest.kt` | 62 | s5-quality |
| `composeApp/src/jvmTest/kotlin/com/illustar0/teishucan/platform/NucleusUpdateEngineTest.kt` | 325 | s5-quality |
| `composeApp/src/jvmTest/kotlin/com/illustar0/teishucan/reminder/AppleNotificationCenterTest.kt` | 110 | s5-quality |

### `desktopApp/src`（1 文件 / 3 行）

| 文件 | 行数 | 读取 |
|---|---:|---|
| `desktopApp/src/main/kotlin/com/illustar0/teishucan/Main.kt` | 3 | s1-platform |

### `swift`（14 文件 / 3,367 行）

| 文件 | 行数 | 读取 |
|---|---:|---|
| `.swiftpm-locks/default/swiftImport/Package.swift` | 26 | lead |
| `.swiftpm-locks/default/swiftImport/subpackages/_composeApp/Package.swift` | 36 | lead |
| `iosApp/ClassWidgetsExtension/ClassWidgetsBundle.swift` | 14 | s6-swift |
| `iosApp/ClassWidgetsExtension/LockScreenClassWidget.swift` | 263 | s6-swift |
| `iosApp/ClassWidgetsExtension/NextClassTimeWidget.swift` | 176 | s6-swift |
| `iosApp/ClassWidgetsExtension/NextClassWidget.swift` | 103 | s6-swift |
| `iosApp/ClassWidgetsExtension/TodayClassesWidget.swift` | 842 | s6-swift |
| `iosApp/ClassWidgetsExtension/WidgetAgenda.swift` | 268 | s6-swift |
| `iosApp/ClassWidgetsExtension/WidgetParts.swift` | 416 | s6-swift |
| `iosApp/ClassWidgetsExtension/WidgetSnapshot.swift` | 379 | s6-swift |
| `iosApp/ClassWidgetsExtension/WidgetTheme.swift` | 232 | s6-swift |
| `iosApp/ClassWidgetsTests/WidgetAgendaTests.swift` | 544 | s6-swift |
| `iosApp/KotlinMultiplatformLinkedPackage/Package.swift` | 36 | s6-swift |
| `iosApp/iosApp/iOSApp.swift` | 32 | s6-swift |
