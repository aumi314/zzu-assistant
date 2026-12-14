(() => {
  'use strict';

  const STATUS = Object.freeze({
    idle: { title: '准备就绪', detail: '尚未检查校园网连接。', action: '立即检查' },
    checking: { title: '正在检查', detail: '正在确认校园网连接状态…', action: '检查中…', busy: true },
    online: { title: '网络正常', detail: '已通过网络连通性检查。', action: '立即检查' },
    login_required: { title: '需要登录', detail: '检测到校园网登录页面，请重新连接。', action: '立即重连' },
    authenticating: { title: '正在认证', detail: '正在使用已保存的凭据登录…', action: '认证中…', busy: true },
    reconnected: { title: '已重新连接', detail: '校园网认证成功，网络已恢复。', action: '立即检查' },
    unavailable: { title: '网络不可用', detail: '当前无法访问校园网，请稍后再试。', action: '立即检查' },
    other_portal: { title: '发现其他门户', detail: '当前连接不是郑大校园网认证页。', action: '立即检查' },
    missing_credentials: { title: '缺少凭据', detail: '请先保存校园网账号和密码。', action: '立即重连' },
    rejected: { title: '认证被拒绝', detail: '账号或密码未通过认证，请检查凭据。', action: '立即重连' },
    cooldown: { title: '自动重连已暂缓', detail: '上次认证被拒绝。可更新凭据或手动重连。', action: '立即重连' },
    error: { title: '发生错误', detail: '检查过程中出现问题，请稍后重试。', action: '立即检查' }
  });

  const elements = {
    statusTitle: document.getElementById('status-title'),
    statusDetail: document.getElementById('status-detail'),
    statusIndicator: document.getElementById('status-indicator'),
    lastChecked: document.getElementById('last-checked'),
    checkButton: document.getElementById('check-now'),
    checkLabel: document.getElementById('check-now-label'),
    autoReconnect: document.getElementById('auto-reconnect'),
    autostart: document.getElementById('autostart'),
    form: document.getElementById('credentials-form'),
    account: document.getElementById('account'),
    password: document.getElementById('password'),
    feedback: document.getElementById('form-feedback'),
    saveButton: document.getElementById('save-credentials'),
    clearButton: document.getElementById('clear-credentials'),
    credentialBadge: document.getElementById('credential-badge'),
    operatorSuffix: document.getElementById('operator-suffix'),
    saveOperator: document.getElementById('save-operator'),
    dataFreshness: document.getElementById('data-freshness'),
    refreshIsps: document.getElementById('refresh-isps'),
    operatorFeedback: document.getElementById('operator-feedback'),
    refreshDevices: document.getElementById('refresh-devices'),
    devicesFeedback: document.getElementById('devices-feedback'),
    deviceList: document.getElementById('device-list'),
    portalLogout: document.getElementById('portal-logout'),
    useXor: document.getElementById('use-xor'),
    casLogin: document.getElementById('cas-login'),
    casLogout: document.getElementById('cas-logout'),
    casFeedback: document.getElementById('cas-feedback'),
    casProfile: document.getElementById('cas-profile'),
    casMfa: document.getElementById('cas-mfa'),
    casMfaHint: document.getElementById('cas-mfa-hint'),
    casSendSms: document.getElementById('cas-send-sms'),
    casSmsCode: document.getElementById('cas-sms-code'),
    casVerifySms: document.getElementById('cas-verify-sms'),
    ecardBalance: document.getElementById('ecard-balance'),
    ecardBalanceValue: document.getElementById('ecard-balance-value'),
    ecardDefaultEnergy: document.getElementById('ecard-default-energy'),
    ecardEnergyFeedback: document.getElementById('ecard-energy-feedback'),
    ecardEnergyCard: document.getElementById('ecard-energy-card'),
    ecardFeedback: document.getElementById('ecard-feedback'),
    locationPath: document.getElementById('location-path'),
    locationBack: document.getElementById('location-back'),
    locationQuery: document.getElementById('location-query'),
    locationList: document.getElementById('location-list'),
    rechargeRoom: document.getElementById('recharge-room'),
    rechargeAmount: document.getElementById('recharge-amount'),
    rechargePassword: document.getElementById('recharge-password'),
    rechargeEnergy: document.getElementById('recharge-energy'),
    rechargeFeedback: document.getElementById('recharge-feedback'),
    rechargeConfirm: document.getElementById('recharge-confirm'),
    rechargeSummary: document.getElementById('recharge-summary'),
    rechargeConfirmYes: document.getElementById('recharge-confirm-yes'),
    rechargeConfirmNo: document.getElementById('recharge-confirm-no'),
    paymentCode: document.getElementById('payment-code'),
    paymentCodeFeedback: document.getElementById('payment-code-feedback'),
    paymentCodeBox: document.getElementById('payment-code-box'),
    paymentCodeValue: document.getElementById('payment-code-value'),
    paymentCodeMeta: document.getElementById('payment-code-meta'),
    txnStart: document.getElementById('txn-start'),
    txnEnd: document.getElementById('txn-end'),
    txnKind: document.getElementById('txn-kind'),
    txnQuery: document.getElementById('txn-query'),
    txnFeedback: document.getElementById('txn-feedback'),
    txnList: document.getElementById('txn-list'),
    rechargeConfig: document.getElementById('recharge-config'),
    rechargeConfigFeedback: document.getElementById('recharge-config-feedback'),
    rechargeAmounts: document.getElementById('recharge-amounts'),
    createOrder: document.getElementById('create-order'),
    orderFeedback: document.getElementById('order-feedback'),
    orderBox: document.getElementById('order-box'),
    orderSummary: document.getElementById('order-summary'),
    loadChannels: document.getElementById('load-channels'),
    openCheckout: document.getElementById('open-checkout'),
    channelList: document.getElementById('channel-list'),
    easSemester: document.getElementById('eas-semester'),
    easLoadTimetable: document.getElementById('eas-load-timetable'),
    easExportIcs: document.getElementById('eas-export-ics'),
    easWeek: document.getElementById('eas-week'),
    easTimetableFeedback: document.getElementById('eas-timetable-feedback'),
    easTimetable: document.getElementById('eas-timetable'),
    easGradeFilter: document.getElementById('eas-grade-filter'),
    easLoadGrades: document.getElementById('eas-load-grades'),
    easGradesFeedback: document.getElementById('eas-grades-feedback'),
    easGradeList: document.getElementById('eas-grade-list'),
    easLoadExams: document.getElementById('eas-load-exams'),
    easExamsFeedback: document.getElementById('eas-exams-feedback'),
    easExamList: document.getElementById('eas-exam-list'),
    easFeedback: document.getElementById('eas-feedback'),
    roomDate: document.getElementById('room-date'),
    roomCampus: document.getElementById('room-campus'),
    roomBuilding: document.getElementById('room-building'),
    roomType: document.getElementById('room-type'),
    roomFloor: document.getElementById('room-floor'),
    roomMinSeats: document.getElementById('room-min-seats'),
    roomFree: document.getElementById('room-free'),
    roomSearch: document.getElementById('room-search'),
    roomSearchAll: document.getElementById('room-search-all'),
    roomFeedback: document.getElementById('room-feedback'),
    roomList: document.getElementById('room-list'),
    planLoad: document.getElementById('plan-load'),
    planFeedback: document.getElementById('plan-feedback'),
    planList: document.getElementById('plan-list'),
    mailUnread: document.getElementById('mail-unread'),
    mailUnreadValue: document.getElementById('mail-unread-value'),
    mailOpen: document.getElementById('mail-open'),
    mailPage: document.getElementById('mail-page'),
    mailLoad: document.getElementById('mail-load'),
    mailFeedback: document.getElementById('mail-feedback'),
    libraryPage: document.getElementById('library-page'),
    librarySize: document.getElementById('library-size'),
    libraryLoad: document.getElementById('library-load'),
    libraryStats: document.getElementById('library-stats'),
    libraryList: document.getElementById('library-list'),
    libraryStatsView: document.getElementById('library-stats-view'),
    libraryFeedback: document.getElementById('library-feedback'),
    mailList: document.getElementById('mail-list'),
    mailDetail: document.getElementById('mail-detail'),
    serviceList: document.getElementById('service-list'),
    serviceFeedback: document.getElementById('service-feedback'),
    easAppList: document.getElementById('eas-app-list'),
    transcriptLoad: document.getElementById('transcript-load'),
    transcriptFeedback: document.getElementById('transcript-feedback'),
    transcriptView: document.getElementById('transcript-view'),
    transcriptHtml: document.getElementById('transcript-html'),
    transcriptCsv: document.getElementById('transcript-csv'),
    mailTo: document.getElementById('mail-to'),
    mailCc: document.getElementById('mail-cc'),
    mailSubject: document.getElementById('mail-subject'),
    mailBody: document.getElementById('mail-body'),
    mailHtml: document.getElementById('mail-html'),
    mailPreview: document.getElementById('mail-preview'),
    mailSend: document.getElementById('mail-send'),
    mailSendFeedback: document.getElementById('mail-send-feedback')
  };

  let snapshot = null;
  let operationPending = false;

  function getCore() {
    const core = window.__TAURI__ && window.__TAURI__.core;
    if (!core || typeof core.invoke !== 'function') {
      throw new Error('桌面服务尚未就绪。');
    }
    return core;
  }

  function invoke(command, args) {
    return getCore().invoke(command, args);
  }

  function readErrorMessage(error) {
    if (typeof error === 'string' && error.trim()) {
      return error;
    }
    if (error && typeof error.message === 'string' && error.message.trim()) {
      return error.message;
    }
    return '操作失败，请稍后重试。';
  }

  function setFeedback(message, kind) {
    elements.feedback.textContent = message;
    if (kind) {
      elements.feedback.dataset.kind = kind;
    } else {
      delete elements.feedback.dataset.kind;
    }
  }

  function formatCheckedTime(value) {
    if (typeof value !== 'number' || !Number.isFinite(value) || value <= 0) {
      return '尚未检查';
    }
    const date = new Date(value * 1000);
    if (Number.isNaN(date.getTime())) {
      return '尚未检查';
    }
    return date.toLocaleString('zh-CN', {
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      hour12: false
    });
  }

  function statusInfo(status) {
    return STATUS[status] || STATUS.error;
  }

  function renderState(data) {
    const state = typeof data.status === 'string' ? data.status : 'error';
    const info = statusInfo(state);
    const busy = Boolean(info.busy) || operationPending;
    const action = operationPending ? '处理中…' : info.action;

    elements.statusTitle.textContent = info.title;
    elements.statusDetail.textContent = data.detail || info.detail;
    elements.statusIndicator.dataset.state = state;
    elements.statusTitle.dataset.state = state;
    elements.lastChecked.textContent = formatCheckedTime(data.last_checked);
    elements.checkLabel.textContent = action;
    elements.checkButton.disabled = busy;
    elements.autoReconnect.disabled = operationPending;
    elements.autostart.disabled = operationPending;
    elements.saveButton.disabled = operationPending;

    if (typeof data.auto_reconnect === 'boolean') {
      elements.autoReconnect.checked = data.auto_reconnect;
    }
    if (typeof data.autostart === 'boolean') {
      elements.autostart.checked = data.autostart;
    }

    const hasCredentials = Boolean(data.has_credentials);
    elements.clearButton.disabled = !hasCredentials || busy;
    elements.credentialBadge.dataset.saved = String(hasCredentials);
    elements.credentialBadge.textContent = hasCredentials ? '已保存' : '未保存';

    elements.account.placeholder = hasCredentials ? '输入新账号以更新凭据' : '请输入校园网账号';
    elements.password.placeholder = hasCredentials ? '输入密码以更新凭据' : '请输入密码';

    if (typeof data.operator_suffix === 'string') {
      elements.operatorSuffix.value = data.operator_suffix;
    }
    if (typeof data.use_xor === 'boolean') {
      elements.useXor.checked = data.use_xor;
    }
  }

  function applySnapshot(data) {
    if (!data || typeof data !== 'object') {
      return;
    }
    snapshot = data;
    if (typeof data.auto_reconnect === 'boolean') {
      elements.autoReconnect.checked = data.auto_reconnect;
    }
    if (typeof data.autostart === 'boolean') {
      elements.autostart.checked = data.autostart;
    }
    renderState(data);
  }

  /// 包一层「操作中」状态：成功返回数据，失败抛出错误交给调用方处理。
  async function refreshFreshness() {
    try {
      const stamps = await invoke('cache_stamps');
      const values = Object.values(stamps || {});
      if (!values.length) {
        elements.dataFreshness.textContent = '暂无缓存';
        return;
      }
      const latest = Math.max(...values) * 1000;
      elements.dataFreshness.textContent = new Date(latest).toLocaleTimeString('zh-CN', {
        hour12: false,
      });
    } catch (error) {
      // 新鲜度只是辅助信息，取不到就保持原值。
    }
  }

  function withOperation(run, options) {
    const reportToMain = !options || options.reportToMain !== false;
    operationPending = true;
    if (snapshot) {
      renderState(snapshot);
    }
    return Promise.resolve()
      .then(run)
      .then((data) => {
        operationPending = false;
        refreshFreshness();
        // 只有带 status 的返回值才是校园网状态快照，其余业务数据不覆盖主状态。
        if (data && typeof data === 'object' && typeof data.status === 'string') {
          applySnapshot(data);
        }
        return data;
      })
      .catch((error) => {
        operationPending = false;
        if (snapshot) {
          renderState(snapshot);
        }
        if (reportToMain) {
          setFeedback(readErrorMessage(error), 'error');
        }
        throw error;
      });
  }

  async function initialize() {
    try {
      await window.__TAURI__.event.listen('campus-status', (event) => applySnapshot(event.payload));
      const data = await invoke('snapshot');
      applySnapshot(data);
    } catch (error) {
      setFeedback(readErrorMessage(error), 'error');
    }
  }

  elements.checkButton.addEventListener('click', () => {
    const canReconnect = ['login_required', 'missing_credentials', 'rejected', 'cooldown'];
    const command = canReconnect.includes(snapshot?.status) ? 'reconnect_now' : 'check_now';
    setFeedback('');
    withOperation(() => invoke(command)).catch(() => {});
  });

  function setToggle(command, enabled) {
    setFeedback('');
    withOperation(() => invoke(command, { enabled })).catch(() => {});
  }

  elements.autoReconnect.addEventListener('change', (event) => {
    setToggle('set_auto_reconnect', elements.autoReconnect.checked);
  });

  elements.autostart.addEventListener('change', (event) => {
    setToggle('set_autostart', elements.autostart.checked);
  });

  elements.form.addEventListener('submit', (event) => {
    event.preventDefault();
    const account = elements.account.value.trim();
    const password = elements.password.value;

    if (!account || !password) {
      setFeedback('请填写账号和密码。', 'error');
      return;
    }

    withOperation(() => invoke('save_credentials', { account, password })).then((data) => {
      if (data) {
        elements.account.value = '';
        elements.password.value = '';
        setFeedback('凭据已保存到本机。', 'success');
      }
    });
  });

  elements.clearButton.addEventListener('click', () => {
    withOperation(() => invoke('clear_credentials')).then((data) => {
      if (data) {
        elements.account.value = '';
        elements.password.value = '';
        setFeedback('凭据已清除。', 'success');
      }
    });
  });

  // ---- 网络工具：Tabs ----
  const tabs = Array.from(document.querySelectorAll('.tab'));
  const panels = Array.from(document.querySelectorAll('.tab-panel'));

  tabs.forEach((tab) => {
    tab.addEventListener('click', () => {
      const name = tab.dataset.tab;
      tabs.forEach((item) => item.classList.toggle('is-active', item === tab));
      panels.forEach((panel) => {
        panel.hidden = panel.dataset.panel !== name;
      });
      if (name === 'eas') {
        loadEasSemesters();
      }
      if (name === 'classroom') {
        loadClassroomOptions();
      }
      if (name === 'mail') {
        refreshMailUnread();
      }
      if (name === 'library') {
        loadLibrary();
      }
      if (name === 'services') {
        loadServices();
        loadEasApps();
      }
    });
  });

  function setHint(element, message, kind) {
    element.textContent = message;
    if (kind) {
      element.dataset.kind = kind;
    } else {
      delete element.dataset.kind;
    }
  }

  elements.saveOperator.addEventListener('click', () => {
    setHint(elements.operatorFeedback, '');
    withOperation(() =>
      invoke('set_operator', {
        operatorSuffix: elements.operatorSuffix.value,
        useXor: elements.useXor.checked
      })
    ).then((data) => {
      if (data) {
        setHint(elements.operatorFeedback, '已保存，下次重连生效。', 'success');
      }
    });
  });

  elements.refreshIsps.addEventListener('click', () => {
    setHint(elements.operatorFeedback, '识别中…');
    invoke('list_isps')
      .then((isps) => {
        if (!Array.isArray(isps) || isps.length === 0) {
          setHint(elements.operatorFeedback, '未识别到运营商列表。');
          return;
        }
        const names = isps.map((isp) => `${isp.name || ''}${isp.suffix || ''}`).join('、');
        setHint(elements.operatorFeedback, `当前可用：${names}`, 'success');
      })
      .catch((error) => setHint(elements.operatorFeedback, readErrorMessage(error), 'error'));
  });

  function renderDevices(devices) {
    elements.deviceList.innerHTML = '';
    if (!Array.isArray(devices)) {
      return;
    }
    devices.forEach((device) => {
      const item = document.createElement('li');
      item.className = 'device-item';

      const info = document.createElement('div');
      info.className = 'device-info';
      const title = document.createElement('strong');
      title.textContent = device.ip || device.mac || '未知设备';
      const meta = document.createElement('small');
      meta.textContent = [device.mac, device.location, device.loginTime]
        .filter(Boolean)
        .join(' · ');
      info.append(title, meta);

      const kick = document.createElement('button');
      kick.type = 'button';
      kick.textContent = '下线';
      kick.addEventListener('click', () => {
        kick.disabled = true;
        withOperation(() => invoke('kick_online_device', { sessionId: device.sessionId }), { reportToMain: false })
          .then(() => setHint(elements.devicesFeedback, '已发送下线指令。', 'success'))
          .catch((error) => setHint(elements.devicesFeedback, readErrorMessage(error), 'error'));
      });

      item.append(info, kick);
      elements.deviceList.append(item);
    });
  }

  elements.refreshDevices.addEventListener('click', () => {
    setHint(elements.devicesFeedback, '查询中…');
    invoke('list_online_devices')
      .then((devices) => {
        renderDevices(devices);
        const count = Array.isArray(devices) ? devices.length : 0;
        setHint(elements.devicesFeedback, `共 ${count} 台在线设备。`);
      })
      .catch((error) => setHint(elements.devicesFeedback, readErrorMessage(error), 'error'));
  });

  elements.portalLogout.addEventListener('click', () => {
    setHint(elements.devicesFeedback, '正在注销…');
    withOperation(() => invoke('portal_logout'), { reportToMain: false })
      .then((data) => {
        if (data) {
          setHint(elements.devicesFeedback, '已注销当前终端。', 'success');
        }
      })
      .catch((error) => setHint(elements.devicesFeedback, readErrorMessage(error), 'error'));
  });

  // ---- 统一身份认证（CAS）----
  function setCasFeedback(message, kind) {
    elements.casFeedback.textContent = message;
    if (kind) {
      elements.casFeedback.dataset.kind = kind;
    } else {
      delete elements.casFeedback.dataset.kind;
    }
  }

  function renderCasProfile(info) {
    if (!info) {
      elements.casProfile.hidden = true;
      elements.casProfile.innerHTML = '';
      return;
    }
    elements.casProfile.hidden = false;
    elements.casProfile.innerHTML = '';
    const name = document.createElement('strong');
    name.textContent = info.name || info.uid || '已登录';
    const meta = document.createElement('small');
    meta.textContent = [info.uid, info.identityTypeName, info.organizationName]
      .filter(Boolean)
      .join(' · ');
    elements.casProfile.append(name, meta);
  }

  function applyCasSnapshot(data) {
    const loggedIn = data && data.loggedIn;
    renderCasProfile(loggedIn ? data.userInfo : null);
    elements.casLogin.hidden = Boolean(loggedIn);
    elements.casLogout.hidden = !loggedIn;
    elements.casMfa.hidden = true;
  }

  function showMfa(status) {
    elements.casMfa.hidden = false;
    elements.casLogin.hidden = true;
    elements.casLogout.hidden = true;
    const phone = status && status.securePhone ? `（${status.securePhone}）` : '';
    setHint(elements.casMfaHint, `需要短信二次验证${phone}，请先发送验证码。`);
  }

  elements.casLogin.addEventListener('click', () => {
    // 复用已保存的校园网账号密码登录统一认证。
    setCasFeedback('正在登录…');
    elements.casLogin.disabled = true;
    invoke('cas_login', {})
      .then((data) => {
        if (data && data.loggedIn) {
          applyCasSnapshot(data);
          setCasFeedback(data.detail || '登录成功。', 'success');
        } else if (data && data.mfa && data.mfa.isRequired) {
          showMfa(data.mfa);
          setCasFeedback(data.detail || '需要二次验证。');
        } else {
          applyCasSnapshot(data);
          setCasFeedback((data && data.detail) || '登录状态不明。');
        }
      })
      .catch((error) => setCasFeedback(readErrorMessage(error), 'error'))
      .finally(() => {
        elements.casLogin.disabled = false;
      });
  });

  elements.casSendSms.addEventListener('click', () => {
    setHint(elements.casMfaHint, '正在发送…');
    invoke('cas_send_sms')
      .then((challenge) => {
        const phone = challenge && challenge.securePhone ? `（${challenge.securePhone}）` : '';
        setHint(elements.casMfaHint, `验证码已发送${phone}，请查收。`, 'success');
      })
      .catch((error) => setHint(elements.casMfaHint, readErrorMessage(error), 'error'));
  });

  elements.casVerifySms.addEventListener('click', () => {
    const code = elements.casSmsCode.value.trim();
    if (!code) {
      setCasFeedback('请输入短信验证码。', 'error');
      return;
    }
    setCasFeedback('正在验证…');
    invoke('cas_verify_sms', { code })
      .then((data) => {
        elements.casSmsCode.value = '';
        applyCasSnapshot(data);
        setCasFeedback(data.detail || '验证通过。', 'success');
      })
      .catch((error) => setCasFeedback(readErrorMessage(error), 'error'));
  });

  elements.casLogout.addEventListener('click', () => {
    setCasFeedback('正在退出…');
    invoke('cas_logout')
      .then((data) => {
        applyCasSnapshot(data);
        setCasFeedback((data && data.detail) || '已退出。', 'success');
      })
      .catch((error) => setCasFeedback(readErrorMessage(error), 'error'));
  });

  // 打开「统一认证」tab 时刷新一次状态。
  tabs
    .filter((tab) => tab.dataset.tab === 'cas')
    .forEach((tab) => {
      tab.addEventListener('click', () => {
        invoke('cas_status')
          .then((data) => {
            applyCasSnapshot(data);
            if (data && data.loggedIn) {
              setCasFeedback(data.detail || '已登录。', 'success');
            }
          })
          .catch(() => {});
      });
    });

  // ---- 校园卡 / 电控 ----
  function setEcardFeedback(message, kind) {
    elements.ecardFeedback.textContent = message;
    if (kind) {
      elements.ecardFeedback.dataset.kind = kind;
    } else {
      delete elements.ecardFeedback.dataset.kind;
    }
  }

  function renderEnergyCard(data) {
    if (!data) {
      elements.ecardEnergyCard.hidden = true;
      elements.ecardEnergyCard.innerHTML = '';
      return;
    }
    elements.ecardEnergyCard.hidden = false;
    elements.ecardEnergyCard.innerHTML = '';
    const room = document.createElement('div');
    room.className = 'energy-room';
    room.textContent = data.roomName ? `${data.roomName}（${data.room}）` : data.room;
    elements.ecardEnergyCard.appendChild(room);
    const rows = [
      ['剩余电量', `${data.remainingEnergy ?? '-'} 度`],
      ['电价', data.unitPrice != null ? `${data.unitPrice} 元/度` : '-'],
      ['电费余额', data.electricityBalance != null ? `${data.electricityBalance} 元` : '-'],
      ['卡余额', data.cardBalance != null ? `${data.cardBalance} 元` : '-'],
      ['表计状态', data.status || '-']
    ];
    for (const [label, value] of rows) {
      const row = document.createElement('div');
      row.className = 'energy-row';
      const l = document.createElement('span');
      l.textContent = label;
      const v = document.createElement('strong');
      v.textContent = value;
      row.append(l, v);
      elements.ecardEnergyCard.appendChild(row);
    }
  }

  elements.ecardBalance.addEventListener('click', () => {
    elements.ecardBalanceValue.textContent = '查询中…';
    invoke('ecard_balance', { force: true })
      .then((data) => {
        elements.ecardBalanceValue.textContent = `卡余额：${data.balance} 元`;
      })
      .catch((error) => {
        elements.ecardBalanceValue.textContent = '';
        setEcardFeedback(readErrorMessage(error), 'error');
      });
  });

  elements.ecardDefaultEnergy.addEventListener('click', () => {
    setHint(elements.ecardEnergyFeedback, '查询中…');
    invoke('ecard_energy', {})
      .then((data) => {
        setHint(elements.ecardEnergyFeedback, '');
        renderEnergyCard(data);
      })
      .catch((error) => setHint(elements.ecardEnergyFeedback, readErrorMessage(error), 'error'));
  });

  // 房间目录浏览：path 元素栈（每层 {parent, id, label}）。
  const locationStack = [];
  const locationLevelNames = ['区域', '楼栋', '单元/楼层', '房间'];

  function currentParent() {
    if (locationStack.length === 0) {
      return '';
    }
    const last = locationStack[locationStack.length - 1];
    return last.id;
  }

  function renderLocationPath() {
    if (locationStack.length === 0) {
      elements.locationPath.textContent = '未选择';
      elements.locationBack.disabled = true;
      elements.locationQuery.disabled = true;
      return;
    }
    elements.locationPath.textContent = locationStack.map((s) => s.label).join(' / ');
    elements.locationBack.disabled = false;
    const isRoom = locationStack.length === 4;
    elements.locationQuery.disabled = !isRoom;
  }

  function loadLocations(parent) {
    elements.locationList.innerHTML = '';
    const hint = document.createElement('li');
    hint.textContent = '加载中…';
    hint.style.color = 'var(--muted)';
    hint.style.fontSize = '12px';
    elements.locationList.appendChild(hint);
    invoke('ecard_locations', { parent })
      .then((map) => {
        elements.locationList.innerHTML = '';
        const entries = Object.entries(map || {});
        if (entries.length === 0) {
          setEcardFeedback('该层没有下级位置。');
          return;
        }
        for (const [id, name] of entries) {
          const li = document.createElement('li');
          const btn = document.createElement('button');
          btn.type = 'button';
          btn.textContent = name;
          btn.addEventListener('click', () => {
            // 房间是第 4 级（索引 3），选中即结束下钻。
            locationStack.push({ parent, id, label: name });
            renderLocationPath();
            if (locationStack.length >= 4) {
              elements.locationList.innerHTML = '';
            } else {
              loadLocations(id);
            }
          });
          li.appendChild(btn);
          elements.locationList.appendChild(li);
        }
      })
      .catch((error) => {
        elements.locationList.innerHTML = '';
        setEcardFeedback(readErrorMessage(error), 'error');
      });
  }

  elements.locationBack.addEventListener('click', () => {
    if (locationStack.length === 0) {
      return;
    }
    locationStack.pop();
    renderLocationPath();
    loadLocations(currentParent());
  });

  elements.locationQuery.addEventListener('click', () => {
    if (locationStack.length < 4) {
      return;
    }
    const room = locationStack[locationStack.length - 1].id;
    setHint(elements.ecardEnergyFeedback, '查询中…');
    invoke('ecard_energy', { room })
      .then((data) => {
        setHint(elements.ecardEnergyFeedback, '');
        renderEnergyCard(data);
      })
      .catch((error) => setHint(elements.ecardEnergyFeedback, readErrorMessage(error), 'error'));
  });

  // 打开「校园卡」tab 时初始化房间目录（区域层）。
  tabs
    .filter((tab) => tab.dataset.tab === 'ecard')
    .forEach((tab) => {
      tab.addEventListener('click', () => {
        locationStack.length = 0;
        renderLocationPath();
        loadLocations('');
      });
    });

  // ---- 电费充值（二次确认）----
  let pendingTicket = null;

  function resetRechargeConfirm() {
    pendingTicket = null;
    elements.rechargeConfirm.hidden = true;
    elements.rechargeSummary.textContent = '';
  }

  elements.rechargeEnergy.addEventListener('click', () => {
    const room = elements.rechargeRoom.value.trim();
    const amount = Number.parseFloat(elements.rechargeAmount.value);
    const password = elements.rechargePassword.value;
    if (!room) {
      setHint(elements.rechargeFeedback, '请填写房间号。', 'error');
      return;
    }
    if (!Number.isFinite(amount) || amount <= 0) {
      setHint(elements.rechargeFeedback, '请填写有效的充值金额。', 'error');
      return;
    }
    if (!password.trim()) {
      setHint(elements.rechargeFeedback, '请填写校园卡支付密码。', 'error');
      return;
    }
    setHint(elements.rechargeFeedback, '正在核对账户…');
    withOperation(async () => {
      const ticket = await invoke('ecard_prepare_energy_recharge', { room, amount, password });
      pendingTicket = ticket.ticket;
      elements.rechargeSummary.textContent = ticket.summary;
      elements.rechargeConfirm.hidden = false;
      setHint(
        elements.rechargeFeedback,
        `请在 ${ticket.expiresIn} 秒内确认，逾期需重新发起。`
      );
    }, { reportToMain: false }).catch((error) =>
      setHint(elements.rechargeFeedback, readErrorMessage(error), 'error')
    );
  });

  elements.rechargeConfirmNo.addEventListener('click', () => {
    resetRechargeConfirm();
    setHint(elements.rechargeFeedback, '已取消，未发生扣款。');
  });

  elements.rechargeConfirmYes.addEventListener('click', () => {
    if (!pendingTicket) {
      return;
    }
    const ticket = pendingTicket;
    resetRechargeConfirm();
    elements.rechargeConfirmYes.disabled = true;
    setHint(elements.rechargeFeedback, '正在扣款…');
    withOperation(async () => {
      const result = await invoke('ecard_confirm_energy_recharge', { ticket });
      setHint(
        elements.rechargeFeedback,
        `充值成功：房间 ${result.room} 已充入 ${result.amount} 元。`
      );
      elements.rechargePassword.value = '';
      return invoke('ecard_energy', { room: result.room });
    }, { reportToMain: false })
      .then((data) => renderEnergyCard(data))
      .catch((error) => setHint(elements.rechargeFeedback, readErrorMessage(error), 'error'))
      .finally(() => {
        elements.rechargeConfirmYes.disabled = false;
      });
  });

  // ---- 在线校园码 ----
  elements.paymentCode.addEventListener('click', () => {
    setHint(elements.paymentCodeFeedback, '获取中…');
    withOperation(() => invoke('ecard_payment_code'), { reportToMain: false })
      .then((data) => {
        setHint(elements.paymentCodeFeedback, '');
        elements.paymentCodeBox.hidden = false;
        elements.paymentCodeValue.textContent = data.code;
        elements.paymentCodeMeta.textContent = `余额 ${data.balance} 元 · 建议 ${data.refreshSeconds} 秒后刷新`;
      })
      .catch((error) => setHint(elements.paymentCodeFeedback, readErrorMessage(error), 'error'));
  });

  // ---- 账单流水 ----
  function renderTransactions(list) {
    elements.txnList.innerHTML = '';
    if (!list || list.length === 0) {
      setHint(elements.txnFeedback, '该时间段没有流水。');
      return;
    }
    setHint(elements.txnFeedback, `共 ${list.length} 条`);
    for (const item of list) {
      const li = document.createElement('li');
      const head = document.createElement('div');
      head.className = 'txn-head';
      const merchant = document.createElement('span');
      merchant.textContent = item.merchantName || '校园卡交易';
      const amount = document.createElement('span');
      amount.className = 'txn-amount';
      amount.textContent = `${item.amount > 0 ? '+' : ''}${item.amount.toFixed(2)} 元`;
      head.append(merchant, amount);
      li.appendChild(head);
      const meta = document.createElement('div');
      meta.className = 'txn-meta';
      const parts = [item.time, item.summary, item.isRefund ? '退款' : ''].filter(Boolean);
      meta.textContent = parts.join(' · ');
      li.appendChild(meta);
      elements.txnList.appendChild(li);
    }
  }

  elements.txnQuery.addEventListener('click', () => {
    const startDate = elements.txnStart.value;
    const endDate = elements.txnEnd.value;
    if (!startDate || !endDate) {
      setHint(elements.txnFeedback, '请选择起止日期。', 'error');
      return;
    }
    setHint(elements.txnFeedback, '查询中…');
    withOperation(() =>
      invoke('ecard_transactions', {
        startDate,
        endDate,
        kind: elements.txnKind.value || null,
        page: 1,
        pageSize: 30
      }),
      { reportToMain: false }
    )
      .then((list) => renderTransactions(list))
      .catch((error) => setHint(elements.txnFeedback, readErrorMessage(error), 'error'));
  });

  // ---- 网页充值 ----
  let selectedAmount = null;
  let currentOrder = null;

  elements.rechargeConfig.addEventListener('click', () => {
    setHint(elements.rechargeConfigFeedback, '查询中…');
    withOperation(() => invoke('ecard_recharge_config'), { reportToMain: false })
      .then((config) => {
        elements.rechargeAmounts.innerHTML = '';
        selectedAmount = null;
        if (!config.isBrowserPaymentEnabled) {
          setHint(elements.rechargeConfigFeedback, '学校暂未开放网页充值。', 'error');
          return;
        }
        setHint(elements.rechargeConfigFeedback, '选择面额');
        for (const amount of config.amounts) {
          const btn = document.createElement('button');
          btn.type = 'button';
          btn.textContent = `${amount} 元`;
          btn.setAttribute('aria-pressed', 'false');
          btn.addEventListener('click', () => {
            selectedAmount = amount;
            for (const sibling of elements.rechargeAmounts.children) {
              sibling.setAttribute('aria-pressed', 'false');
            }
            btn.setAttribute('aria-pressed', 'true');
          });
          elements.rechargeAmounts.appendChild(btn);
        }
      })
      .catch((error) => setHint(elements.rechargeConfigFeedback, readErrorMessage(error), 'error'));
  });

  elements.createOrder.addEventListener('click', () => {
    if (!selectedAmount) {
      setHint(elements.orderFeedback, '请先选择充值面额。', 'error');
      return;
    }
    setHint(elements.orderFeedback, '创建订单中…');
    withOperation(() => invoke('ecard_create_recharge_order', { amount: selectedAmount }), { reportToMain: false })
      .then((order) => {
        currentOrder = order;
        setHint(elements.orderFeedback, '');
        elements.orderBox.hidden = false;
        elements.orderSummary.textContent = `订单 ${order.orderId}：${order.amount} 元，请在收银台完成支付（校园卡余额不会直接扣除）。`;
        elements.channelList.innerHTML = '';
      })
      .catch((error) => setHint(elements.orderFeedback, readErrorMessage(error), 'error'));
  });

  elements.loadChannels.addEventListener('click', () => {
    if (!currentOrder) {
      return;
    }
    setHint(elements.orderFeedback, '获取支付渠道中…');
    withOperation(() => invoke('ecard_payment_channels', { order: currentOrder }), { reportToMain: false })
      .then((channels) => {
        elements.channelList.innerHTML = '';
        setHint(elements.orderFeedback, '选择支付渠道');
        for (const channel of channels) {
          const btn = document.createElement('button');
          btn.type = 'button';
          btn.textContent = channel.name;
          btn.addEventListener('click', () => {
            setHint(elements.orderFeedback, `正在发起 ${channel.name}…`);
            withOperation(() =>
              invoke('ecard_prepare_payment', { order: currentOrder, channel }),
              { reportToMain: false }
            )
              .then((action) => {
                if (action.kind === 'redirect') {
                  setHint(elements.orderFeedback, `请打开支付链接：${action.url}`);
                } else {
                  const names = action.fields.map((f) => f.name).join(', ');
                  setHint(
                    elements.orderFeedback,
                    `支付宝表单已生成（${names}），提交地址：${action.url}`
                  );
                }
              })
              .catch((error) =>
                setHint(elements.orderFeedback, readErrorMessage(error), 'error')
              );
          });
          elements.channelList.appendChild(btn);
        }
      })
      .catch((error) => setHint(elements.orderFeedback, readErrorMessage(error), 'error'));
  });

  elements.openCheckout.addEventListener('click', () => {
    if (!currentOrder) {
      return;
    }
    setHint(elements.orderFeedback, `收银台地址：${currentOrder.checkoutUrl}`);
  });

  // ---- 教务（EAS） ----
  const WEEKDAY_NAMES = ['周一', '周二', '周三', '周四', '周五', '周六', '周日'];
  let easSemestersLoaded = false;
  let easSessionCache = [];
  let easTimetableLoaded = false;

  function weekdayName(value) {
    const index = Number(value);
    return WEEKDAY_NAMES[index - 1] || '周?';
  }

  function appendText(parent, tag, text, className) {
    const node = document.createElement(tag);
    node.textContent = text;
    if (className) {
      node.className = className;
    }
    parent.appendChild(node);
    return node;
  }

  function unitsText(session) {
    if (!session.startUnit || !session.endUnit) {
      return '节次未知';
    }
    return `${session.startUnit}-${session.endUnit} 节`;
  }

  function clockText(session) {
    if (!session.startTime || !session.endTime) {
      return '';
    }
    return `${session.startTime}-${session.endTime}`;
  }

  function renderTimetable(sessions, weekFilter) {
    elements.easTimetable.innerHTML = '';
    const list = Array.isArray(sessions) ? sessions : [];
    const filtered = weekFilter
      ? list.filter((session) => Number(session.weekIndex) === Number(weekFilter))
      : list;
    if (filtered.length === 0) {
      appendText(
        elements.easTimetable,
        'li',
        weekFilter ? `第 ${weekFilter} 周没有排课。` : '没有符合条件的课程。',
        'empty-row'
      );
      return;
    }
    let currentWeek = null;
    for (const session of filtered) {
      if (session.weekIndex !== currentWeek) {
        currentWeek = session.weekIndex;
        appendText(
          elements.easTimetable,
          'li',
          currentWeek ? `第 ${currentWeek} 周` : '教学周未知',
          'schedule-week'
        );
      }
      const row = document.createElement('li');
      row.className = 'schedule-row';
      const head = document.createElement('div');
      head.className = 'schedule-head';
      appendText(head, 'strong', session.courseName);
      appendText(
        head,
        'span',
        `${weekdayName(session.weekday)} · ${unitsText(session)}${clockText(session) ? ' · ' + clockText(session) : ''}`,
        'schedule-when'
      );
      row.appendChild(head);
      const meta = [];
      if (session.place) {
        meta.push(session.place);
      }
      if (session.teacher) {
        meta.push(session.teacher);
      }
      if (session.courseType) {
        meta.push(session.courseType);
      }
      if (session.state && session.state !== '正常') {
        meta.push(session.state);
      }
      if (meta.length > 0) {
        appendText(row, 'p', meta.join(' · '), 'schedule-meta');
      }
      elements.easTimetable.appendChild(row);
    }
  }

  function gradeDetailItems(grade) {
    const items = [];
    const add = (label, value) => {
      if (value === null || value === undefined || value === '') {
        return;
      }
      items.push([label, String(value)]);
    };
    add('课程代码', grade.courseCode);
    add('学期', grade.semester);
    add('学分', typeof grade.credits === 'number' ? String(grade.credits) : grade.credits);
    add('绩点', typeof grade.gp === 'number' ? grade.gp.toFixed(2) : grade.gp);
    add('成绩', grade.score);
    add('修读性质', grade.studyType);
    add('成绩状态', grade.state);
    if (typeof grade.passed === 'boolean') {
      add('是否通过', grade.passed ? '通过' : '未通过');
    }
    if (grade.retake) {
      add('重修', '是');
    }
    return items;
  }

  function renderGrades(grades) {
    elements.easGradeList.innerHTML = '';
    if (!Array.isArray(grades) || grades.length === 0) {
      appendText(elements.easGradeList, 'li', '没有符合条件的成绩。', 'empty-row');
      return;
    }
    for (const grade of grades) {
      const row = document.createElement('li');
      row.className = 'grade-row grade-row-toggle';
      row.tabIndex = 0;
      row.setAttribute('role', 'button');
      row.setAttribute('aria-expanded', 'false');
      const head = document.createElement('div');
      head.className = 'grade-head';
      appendText(head, 'strong', grade.courseName);
      const scoreWrap = document.createElement('span');
      scoreWrap.className = 'grade-score';
      appendText(scoreWrap, 'span', grade.score || '-');
      appendText(scoreWrap, 'span', ' ›', 'grade-caret');
      head.appendChild(scoreWrap);
      row.appendChild(head);
      const meta = [];
      if (grade.semester) {
        meta.push(grade.semester);
      }
      if (typeof grade.credits === 'number') {
        meta.push(`${grade.credits} 学分`);
      }
      if (typeof grade.gp === 'number') {
        meta.push(`绩点 ${grade.gp.toFixed(2)}`);
      }
      if (grade.studyType) {
        meta.push(grade.studyType);
      }
      if (meta.length > 0) {
        appendText(row, 'p', meta.join(' · '), 'grade-meta');
      }
      const detail = document.createElement('dl');
      detail.className = 'grade-detail';
      detail.hidden = true;
      const items = gradeDetailItems(grade);
      if (items.length === 0) {
        appendText(detail, 'dd', '这门课没有更多明细。', 'grade-detail-empty');
      } else {
        for (const [label, value] of items) {
          appendText(detail, 'dt', label);
          appendText(detail, 'dd', value);
        }
      }
      row.appendChild(detail);
      const toggle = () => {
        const expanded = detail.hidden;
        detail.hidden = !expanded;
        row.classList.toggle('expanded', expanded);
        row.setAttribute('aria-expanded', expanded ? 'true' : 'false');
      };
      row.addEventListener('click', toggle);
      row.addEventListener('keydown', (event) => {
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault();
          toggle();
        }
      });
      elements.easGradeList.appendChild(row);
    }
  }

  function renderExams(exams) {
    elements.easExamList.innerHTML = '';
    if (!Array.isArray(exams) || exams.length === 0) {
      appendText(elements.easExamList, 'li', '没有待考安排。', 'empty-row');
      return;
    }
    for (const exam of exams) {
      const row = document.createElement('li');
      row.className = 'exam-row';
      const head = document.createElement('div');
      head.className = 'exam-head';
      appendText(head, 'strong', exam.courseName);
      const when = exam.date
        ? `${exam.date}${exam.startTime ? ' ' + exam.startTime : ''}${exam.endTime ? '-' + exam.endTime : ''}`
        : '时间待定';
      appendText(head, 'span', when, 'exam-when');
      row.appendChild(head);
      const meta = [];
      if (exam.place) {
        meta.push(exam.place);
      }
      if (exam.seatNumber) {
        meta.push(`座位 ${exam.seatNumber}`);
      }
      if (exam.examType) {
        meta.push(exam.examType);
      }
      if (meta.length > 0) {
        appendText(row, 'p', meta.join(' · '), 'exam-meta');
      }
      elements.easExamList.appendChild(row);
    }
  }

  async function loadEasSemesters() {
    if (easSemestersLoaded) {
      return;
    }
    try {
      const semesters = await invoke('eas_semesters');
      elements.easSemester.innerHTML = '';
      const current = document.createElement('option');
      current.value = '';
      current.textContent = '当前学期';
      elements.easSemester.appendChild(current);
      for (const semester of semesters || []) {
        const option = document.createElement('option');
        option.value = String(semester.id);
        option.textContent = semester.nameZh || semester.code || String(semester.id);
        elements.easSemester.appendChild(option);
      }
      easSemestersLoaded = true;
    } catch (error) {
      setHint(elements.easFeedback, readErrorMessage(error), 'error');
    }
  }

  function loadTimetable() {
    const semester = elements.easSemester.value ? Number(elements.easSemester.value) : null;
    const week = elements.easWeek.value ? Number(elements.easWeek.value) : null;
    setHint(
      elements.easTimetableFeedback,
      easTimetableLoaded ? '刷新中…' : '加载中…'
    );
    withOperation(
      () => invoke('eas_timetable', { semester, week: null, experiments: false }),
      { reportToMain: false }
    )
      .then((sessions) => {
        easSessionCache = Array.isArray(sessions) ? sessions : [];
        easTimetableLoaded = true;
        renderTimetable(easSessionCache, week);
        setHint(
          elements.easTimetableFeedback,
          week
            ? `${easSessionCache.length} 条排课 · 已筛第 ${week} 周`
            : `${easSessionCache.length} 条排课`,
          'success'
        );
      })
      .catch((error) => setHint(elements.easTimetableFeedback, readErrorMessage(error), 'error'));
  }

  elements.easLoadTimetable.addEventListener('click', loadTimetable);

  elements.easWeek.addEventListener('input', () => {
    if (!easTimetableLoaded) {
      return;
    }
    const raw = elements.easWeek.value.trim();
    const week = raw ? Number(raw) : null;
    renderTimetable(easSessionCache, week);
    setHint(
      elements.easTimetableFeedback,
      week ? `已筛第 ${week} 周` : `共 ${easSessionCache.length} 条排课`,
      'success'
    );
  });

  elements.easSemester.addEventListener('change', () => {
    easSessionCache = [];
    if (easTimetableLoaded) {
      loadTimetable();
    }
  });

  elements.easExportIcs.addEventListener('click', () => {
    const semester = elements.easSemester.value ? Number(elements.easSemester.value) : null;
    setHint(elements.easTimetableFeedback, '导出中…');
    withOperation(
      () => invoke('eas_export_ics', { semester }),
      { reportToMain: false }
    )
      .then((path) => setHint(elements.easTimetableFeedback, `已导出到 ${path}`, 'success'))
      .catch((error) => setHint(elements.easTimetableFeedback, readErrorMessage(error), 'error'));
  });

  elements.easLoadGrades.addEventListener('click', () => {
    const keyword = elements.easGradeFilter.value.trim();
    setHint(elements.easGradesFeedback, '查询中…');
    withOperation(
      () => invoke('eas_grades', { semester: keyword || null }),
      { reportToMain: false }
    )
      .then((grades) => {
        renderGrades(grades);
        setHint(
          elements.easGradesFeedback,
          `${Array.isArray(grades) ? grades.length : 0} 门课程`,
          'success'
        );
      })
      .catch((error) => setHint(elements.easGradesFeedback, readErrorMessage(error), 'error'));
  });

  elements.easLoadExams.addEventListener('click', () => {
    setHint(elements.easExamsFeedback, '查询中…');
    withOperation(() => invoke('eas_exams', { force: true }), { reportToMain: false })
      .then((exams) => {
        renderExams(exams);
        setHint(
          elements.easExamsFeedback,
          `${Array.isArray(exams) ? exams.length : 0} 场待考`,
          'success'
        );
      })
      .catch((error) => setHint(elements.easExamsFeedback, readErrorMessage(error), 'error'));
  });

  // ---- 空教室 ----
  let classroomOptionsLoaded = false;

  function fillSelect(select, placeholder, options) {
    select.innerHTML = '';
    const head = document.createElement('option');
    head.value = '';
    head.textContent = placeholder;
    select.appendChild(head);
    for (const option of options) {
      const node = document.createElement('option');
      node.value = String(option.id);
      node.textContent = option.name;
      select.appendChild(node);
    }
  }

  function loadClassroomOptions() {
    if (classroomOptionsLoaded) {
      return;
    }
    classroomOptionsLoaded = true;
    withOperation(() => invoke('eas_classroom_catalog'), { reportToMain: false })
      .then((catalog) => {
        fillSelect(elements.roomCampus, '全部校区', catalog.campuses || []);
        fillSelect(elements.roomBuilding, '全部楼栋', catalog.buildings || []);
        fillSelect(elements.roomType, '全部房型', catalog.roomTypes || []);
        const floors = (catalog.floors || []).map((floor) => ({ id: floor, name: `${floor} 层` }));
        fillSelect(elements.roomFloor, '全部楼层', floors);
      })
      .catch((error) => {
        classroomOptionsLoaded = false;
        setHint(elements.roomFeedback, readErrorMessage(error), 'error');
      });
  }

  function roomQuery(all) {
    const campus = elements.roomCampus.value;
    const building = elements.roomBuilding.value;
    const roomType = elements.roomType.value;
    const floor = elements.roomFloor.value;
    const minSeats = elements.roomMinSeats.value;
    return {
      date: elements.roomDate.value || null,
      campus: campus ? Number(campus) : null,
      buildings: building ? [Number(building)] : [],
      roomTypes: roomType ? [Number(roomType)] : [],
      floors: floor ? [Number(floor)] : [],
      minSeats: minSeats ? Number(minSeats) : null,
      free: elements.roomFree.checked,
      all,
      page: 1,
      size: 44
    };
  }

  function renderRooms(page) {
    elements.roomList.innerHTML = '';
    const items = (page && page.items) || [];
    if (items.length === 0) {
      appendText(elements.roomList, 'li', '没有符合条件的教室。', 'empty-row');
      return;
    }
    for (const room of items) {
      const row = document.createElement('li');
      const head = document.createElement('div');
      head.className = 'txn-head';
      appendText(head, 'span', room.name || room.id);
      appendText(head, 'span', room.campus || '');
      row.appendChild(head);
      const detail = (room.occupations || [])
        .map((item) => {
          const clock =
            item.startTime && item.endTime ? `${item.startTime}-${item.endTime}` : '时段未知';
          return `${clock} ${item.activityName || '占用'}`;
        })
        .join('；');
      const meta = [room.id, detail || '整天空闲'].filter(Boolean).join(' · ');
      appendText(row, 'div', meta, 'txn-meta');
      elements.roomList.appendChild(row);
    }
  }

  function searchRooms(all) {
    setHint(elements.roomFeedback, all ? '正在抓取全部页…' : '查询中…');
    withOperation(() => invoke('eas_classrooms', roomQuery(all)), { reportToMain: false })
      .then((page) => {
        renderRooms(page);
        const count = page && Array.isArray(page.items) ? page.items.length : 0;
        setHint(
          elements.roomFeedback,
          `共 ${page ? page.totalItems : 0} 间，本页 ${count} 间`,
          'success'
        );
      })
      .catch((error) => setHint(elements.roomFeedback, readErrorMessage(error), 'error'));
  }

  elements.roomSearch.addEventListener('click', () => searchRooms(false));
  elements.roomSearchAll.addEventListener('click', () => searchRooms(true));

  // ---- 培养方案 ----
  function renderPlanModule(module, depth) {
    const box = document.createElement('div');
    box.style.paddingLeft = `${depth * 12}px`;
    const title = document.createElement('p');
    title.className = 'plan-title';
    const required = module.requiredCredits == null ? '不限' : module.requiredCredits;
    title.textContent = `${module.kind || '模块'} · 已通过 ${module.passedCredits} / 要求 ${required} 学分`;
    box.appendChild(title);
    for (const course of module.courses || []) {
      const score = course.score == null ? '-' : course.score;
      appendText(
        box,
        'p',
        `${course.courseName} · ${course.credits == null ? '-' : course.credits} 学分 · ${score}`,
        'plan-course'
      );
    }
    for (const child of module.children || []) {
      box.appendChild(renderPlanModule(child, depth + 1));
    }
    return box;
  }

  function renderPlans(plans) {
    elements.planList.innerHTML = '';
    if (!Array.isArray(plans) || plans.length === 0) {
      appendText(elements.planList, 'p', '没有查询到培养方案。', 'empty-row');
      return;
    }
    for (const plan of plans) {
      const card = document.createElement('details');
      card.className = 'location-browser';
      const summary = document.createElement('summary');
      summary.textContent = plan.cultivateName || plan.cultivateCode;
      card.appendChild(summary);
      const percent =
        typeof plan.progressPercent === 'number' ? `${plan.progressPercent}%` : '未知';
      appendText(
        card,
        'p',
        `已通过 ${plan.passedCredits} 学分，在修 ${plan.takingCredits} 学分，完成度 ${percent}`,
        'inline-hint'
      );
      for (const module of plan.modules || []) {
        card.appendChild(renderPlanModule(module, 0));
      }
      if (Array.isArray(plan.outOfPlanCourses) && plan.outOfPlanCourses.length > 0) {
        appendText(card, 'p', `方案外课程 ${plan.outOfPlanCourses.length} 门`, 'inline-hint');
      }
      elements.planList.appendChild(card);
    }
  }

  elements.planLoad.addEventListener('click', () => {
    setHint(elements.planFeedback, '查询中…');
    withOperation(() => invoke('eas_plan'), { reportToMain: false })
      .then((plans) => {
        renderPlans(plans);
        setHint(elements.planFeedback, `${Array.isArray(plans) ? plans.length : 0} 套方案`, 'success');
      })
      .catch((error) => setHint(elements.planFeedback, readErrorMessage(error), 'error'));
  });

  // ---- 成绩单 ----
  function renderTranscript(transcript) {
    elements.transcriptView.innerHTML = '';
    const gpa = transcript.gpa == null ? '—' : transcript.gpa.toFixed(2);
    const rank = transcript.rank
      ? `专业年级排名 ${transcript.rank.rank}/${transcript.rank.total}`
      : '暂无排名';
    const earned = transcript.earnedCredits == null ? '0' : transcript.earnedCredits.toFixed(1);
    appendText(
      elements.transcriptView,
      'p',
      `累计绩点 ${gpa} · ${rank} · 已通过 ${earned} 学分`,
      'plan-title'
    );
    for (const semester of transcript.semesters || []) {
      const card = document.createElement('details');
      card.className = 'location-browser';
      const summary = document.createElement('summary');
      const termGpa = semester.gpa == null ? '—' : semester.gpa.toFixed(2);
      summary.textContent = `${semester.name || semester.code} · ${(semester.courses || []).length} 门 · 学期绩点 ${termGpa}`;
      card.appendChild(summary);
      for (const course of semester.courses || []) {
        const score = course.score == null ? '未出分' : course.score;
        const point = course.gradePoint == null ? '—' : course.gradePoint.toFixed(2);
        const flags = [course.retake ? '重修' : '', course.state === 'normal' ? '' : course.state]
          .filter(Boolean)
          .join(' ');
        appendText(
          card,
          'p',
          `${course.courseCode} ${course.courseName} · ${course.credits == null ? '-' : course.credits} 学分 · ${score} · 绩点 ${point}${flags ? ` · ${flags}` : ''}`,
          'plan-course'
        );
        if (course.detail) {
          appendText(card, 'p', `构成：${course.detail}`, 'inline-hint');
        }
      }
      elements.transcriptView.appendChild(card);
    }
  }

  elements.transcriptLoad.addEventListener('click', () => {
    setHint(elements.transcriptFeedback, '查询中…');
    withOperation(() => invoke('eas_transcript'), { reportToMain: false })
      .then((transcript) => {
        renderTranscript(transcript);
        const count = Array.isArray(transcript.semesters) ? transcript.semesters.length : 0;
        setHint(elements.transcriptFeedback, `${count} 个学期`, 'success');
      })
      .catch((error) => setHint(elements.transcriptFeedback, readErrorMessage(error), 'error'));
  });

  // ---- 邮箱 ----
  function renderLibrary(history) {
    elements.libraryList.replaceChildren();
    if (!history.items.length) {
      const empty = document.createElement('li');
      empty.className = 'mail-empty';
      empty.textContent = `没有借阅记录（第 ${history.page} 页）`;
      elements.libraryList.append(empty);
      return;
    }
    for (const record of history.items) {
      const item = document.createElement('li');
      item.className = 'mail-item';
      const title = document.createElement('div');
      title.className = 'mail-subject';
      title.textContent = record.bookTitle;
      const meta = document.createElement('div');
      meta.className = 'mail-meta';
      const returned =
        !record.returnTime || record.returnTime.trim() === '-'
          ? '未还'
          : `已还 ${record.returnTime}`;
      meta.textContent = `${record.author}｜借出 ${record.loanDate}｜${returned}`;
      item.append(title, meta);
      elements.libraryList.append(item);
    }
  }

  async function loadLibrary() {
    if (!elements.libraryLoad) {
      return;
    }
    const page = Number(elements.libraryPage?.value || 1);
    const size = Number(elements.librarySize?.value || 20);
    setHint(elements.libraryFeedback, '正在读取借阅记录…');
    try {
      const history = await invoke('library_borrow', { page, size });
      renderLibrary(history);
      setHint(
        elements.libraryFeedback,
        `第 ${history.page} 页，共 ${history.total} 条`,
        'success',
      );
    } catch (error) {
      setHint(elements.libraryFeedback, readErrorMessage(error), 'error');
    }
  }

  async function loadLibraryStats() {
    if (!elements.libraryStats) {
      return;
    }
    setHint(elements.libraryFeedback, '正在读取借阅统计…');
    try {
      const stats = await invoke('library_stats', { force: true });
      elements.libraryStatsView.hidden = false;
      elements.libraryStatsView.textContent = JSON.stringify(stats, null, 2);
      setHint(elements.libraryFeedback, '统计已更新', 'success');
    } catch (error) {
      setHint(elements.libraryFeedback, readErrorMessage(error), 'error');
    }
  }

  function refreshMailUnread() {
    withOperation(() => invoke('mail_unread', { force: true }), { reportToMain: false })
      .then((count) => setHint(elements.mailUnreadValue, `未读 ${count} 封`))
      .catch((error) => setHint(elements.mailUnreadValue, readErrorMessage(error), 'error'));
  }

  function renderMails(page) {
    elements.mailList.innerHTML = '';
    const items = (page && page.items) || [];
    if (items.length === 0) {
      appendText(elements.mailList, 'li', '收件箱没有邮件。', 'empty-row');
      return;
    }
    for (const message of items) {
      const row = document.createElement('li');
      const head = document.createElement('div');
      head.className = 'txn-head';
      appendText(head, 'span', `${message.isRead ? '' : '● '}${message.subject || '(无主题)'}`);
      appendText(head, 'span', message.receivedTime || '');
      row.appendChild(head);
      appendText(
        row,
        'div',
        [message.from, message.summary].filter(Boolean).join(' · '),
        'txn-meta'
      );
      const actions = document.createElement('div');
      actions.className = 'inline-actions';
      const read = document.createElement('button');
      read.type = 'button';
      read.className = 'secondary-button compact';
      read.textContent = '读取正文';
      read.addEventListener('click', () => showMailDetail(message.id));
      actions.appendChild(read);
      row.appendChild(actions);
      elements.mailList.appendChild(row);
    }
  }

  function showMailDetail(id) {
    elements.mailDetail.hidden = false;
    elements.mailDetail.innerHTML = '';
    appendText(elements.mailDetail, 'p', '正在读取…', 'inline-hint');
    withOperation(() => invoke('mail_detail', { folder: 1, id }), { reportToMain: false })
      .then((detail) => {
        elements.mailDetail.innerHTML = '';
        appendText(elements.mailDetail, 'h4', detail.subject || '(无主题)');
        appendText(
          elements.mailDetail,
          'p',
          `发件人：${(detail.from || []).join('，') || '—'}　时间：${detail.sentTime || '—'}`,
          'txn-meta'
        );
        if (detail.attachments && detail.attachments.length > 0) {
          const list = document.createElement('ul');
          list.className = 'mail-attachment-list';
          for (const attachment of detail.attachments) {
            const item = document.createElement('li');
            appendText(
              item,
              'span',
              `${attachment.filename}（${attachment.contentType}，约 ${Math.round(
                attachment.estimateSize / 1024
              )} KB）`
            );
            const save = document.createElement('button');
            save.type = 'button';
            save.className = 'secondary-button compact';
            save.textContent = '下载';
            save.addEventListener('click', () => downloadMailAttachment(id, attachment.id, save));
            item.appendChild(save);
            list.appendChild(item);
          }
          elements.mailDetail.appendChild(list);
        } else {
          appendText(elements.mailDetail, 'p', '无附件', 'txn-meta');
        }
        const body = (detail.text && detail.text.trim()) || detail.html || '（正文为空）';
        const pre = document.createElement('pre');
        pre.className = 'mail-body-preview';
        pre.textContent = body;
        elements.mailDetail.appendChild(pre);
      })
      .catch((error) => {
        elements.mailDetail.innerHTML = '';
        appendText(elements.mailDetail, 'p', readErrorMessage(error), 'inline-hint error');
      });
  }

  function downloadMailAttachment(id, attachmentId, button) {
    button.disabled = true;
    button.textContent = '下载中…';
    withOperation(() => invoke('mail_download', { folder: 1, id, attachment: attachmentId }), {
      reportToMain: false
    })
      .then((result) => {
        button.textContent = '已保存';
        setHint(elements.mailFeedback, `已保存到 ${result.path}`, 'success');
      })
      .catch((error) => {
        button.disabled = false;
        button.textContent = '下载';
        setHint(elements.mailFeedback, readErrorMessage(error), 'error');
      });
  }

  elements.mailUnread.addEventListener('click', refreshMailUnread);
  elements.libraryLoad.addEventListener('click', loadLibrary);
    elements.libraryStats.addEventListener('click', loadLibraryStats);

  elements.mailLoad.addEventListener('click', () => {
    const page = elements.mailPage.value ? Number(elements.mailPage.value) : 1;
    setHint(elements.mailFeedback, '加载中…');
    withOperation(() => invoke('mail_messages', { page, size: 20 }), { reportToMain: false })
      .then((result) => {
        renderMails(result);
        setHint(
          elements.mailFeedback,
          `共 ${result.totalItems} 封，第 ${result.page}/${result.totalPages || 1} 页`,
          'success'
        );
      })
      .catch((error) => setHint(elements.mailFeedback, readErrorMessage(error), 'error'));
  });

  elements.mailOpen.addEventListener('click', () => {
    setHint(elements.mailFeedback, '正在打开…');
    withOperation(() => invoke('mail_webmail_url'), { reportToMain: false })
      .then((url) => invoke('open_url', { url }))
      .then(() => setHint(elements.mailFeedback, '已在浏览器中打开。', 'success'))
      .catch((error) => setHint(elements.mailFeedback, readErrorMessage(error), 'error'));
  });

  function exportTranscript(format) {
    setHint(elements.transcriptFeedback, `导出 ${format.toUpperCase()}…`);
    withOperation(() => invoke('eas_export_transcript', { format }), { reportToMain: false })
      .then((path) => setHint(elements.transcriptFeedback, `已导出到 ${path}`, 'success'))
      .catch((error) => setHint(elements.transcriptFeedback, readErrorMessage(error), 'error'));
  }

  elements.transcriptHtml.addEventListener('click', () => exportTranscript('html'));
  elements.transcriptCsv.addEventListener('click', () => exportTranscript('csv'));

  let mailArmed = null;

  function splitAddresses(value) {
    return value
      .split(/[,，;；\s]+/)
      .map((item) => item.trim())
      .filter(Boolean);
  }

  function readMailDraft() {
    return {
      to: splitAddresses(elements.mailTo.value),
      cc: splitAddresses(elements.mailCc.value),
      subject: elements.mailSubject.value.trim(),
      body: elements.mailBody.value,
      html: elements.mailHtml.checked
    };
  }

  elements.mailPreview.addEventListener('click', () => {
    const draft = readMailDraft();
    if (!draft.to.length) {
      setHint(elements.mailSendFeedback, '请先填写收件人', 'error');
      return;
    }
    if (!draft.subject) {
      setHint(elements.mailSendFeedback, '请先填写主题', 'error');
      return;
    }
    if (!draft.body.trim()) {
      setHint(elements.mailSendFeedback, '请先填写正文', 'error');
      return;
    }
    const cc = draft.cc.length ? `，抄送 ${draft.cc.join('，')}` : '';
    setHint(
      elements.mailSendFeedback,
      `将发送给 ${draft.to.join('，')}${cc}：${draft.subject}（${draft.body.length} 字，${draft.html ? 'HTML' : '纯文本'}）`
    );
  });

  elements.mailSend.addEventListener('click', () => {
    const draft = readMailDraft();
    if (!draft.to.length || !draft.subject || !draft.body.trim()) {
      setHint(elements.mailSendFeedback, '收件人、主题、正文都不能为空', 'error');
      return;
    }
    const signature = JSON.stringify(draft);
    if (mailArmed !== signature) {
      mailArmed = signature;
      elements.mailSend.textContent = '确认发送';
      setHint(elements.mailSendFeedback, '再点一次「确认发送」才会真实投递，5 秒内有效。');
      window.setTimeout(() => {
        mailArmed = null;
        elements.mailSend.textContent = '发送';
      }, 5000);
      return;
    }
    mailArmed = null;
    elements.mailSend.textContent = '发送';
    setHint(elements.mailSendFeedback, '发送中…');
    withOperation(() => invoke('mail_send', draft), { reportToMain: false })
      .then((receipt) => {
        const id = receipt && receipt.messageId ? `，编号 ${receipt.messageId}` : '';
        setHint(elements.mailSendFeedback, `已发送${id}`, 'success');
      })
      .catch((error) => setHint(elements.mailSendFeedback, readErrorMessage(error), 'error'));
  });

  // ---- 业务系统 ----
  function loadServices() {
    if (elements.serviceList.childElementCount > 0) {
      return;
    }
    withOperation(() => invoke('service_list'), { reportToMain: false })
      .then((list) => {
        elements.serviceList.innerHTML = '';
        for (const service of list || []) {
          const row = document.createElement('li');
          const button = document.createElement('button');
          button.type = 'button';
          button.className = 'secondary-button compact';
          button.textContent = service.label;
          button.addEventListener('click', () => {
            setHint(elements.serviceFeedback, '正在生成跳转地址…');
            withOperation(() => invoke('service_link', { service: service.key }), {
              reportToMain: false
            })
              .then((link) => invoke('open_url', { url: link.url }))
              .then(() => setHint(elements.serviceFeedback, '已在浏览器中打开。', 'success'))
              .catch((error) => setHint(elements.serviceFeedback, readErrorMessage(error), 'error'));
          });
          row.appendChild(button);
          elements.serviceList.appendChild(row);
        }
      })
      .catch((error) => setHint(elements.serviceFeedback, readErrorMessage(error), 'error'));
  }

  // ---- 教务页面 ----
  function loadEasApps() {
    if (elements.easAppList.childElementCount > 0) {
      return;
    }
    withOperation(() => invoke('eas_app_list'), { reportToMain: false })
      .then((list) => {
        elements.easAppList.innerHTML = '';
        for (const app of list || []) {
          const row = document.createElement('li');
          const button = document.createElement('button');
          button.type = 'button';
          button.className = 'secondary-button compact';
          button.textContent = app.label;
          button.addEventListener('click', () => {
            setHint(elements.serviceFeedback, '正在生成教务页面地址…');
            withOperation(() => invoke('eas_app_link', { appKey: app.key }), {
              reportToMain: false
            })
              .then((link) => invoke('open_url', { url: link.url }))
              .then(() => setHint(elements.serviceFeedback, '已在浏览器中打开。', 'success'))
              .catch((error) => setHint(elements.serviceFeedback, readErrorMessage(error), 'error'));
          });
          row.appendChild(button);
          elements.easAppList.appendChild(row);
        }
      })
      .catch((error) => setHint(elements.serviceFeedback, readErrorMessage(error), 'error'));
  }

  initialize();
})();
