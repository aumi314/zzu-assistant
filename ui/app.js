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
    credentialBadge: document.getElementById('credential-badge')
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

  function withOperation(run) {
    operationPending = true;
    if (snapshot) {
      renderState(snapshot);
    }
    return Promise.resolve()
      .then(run)
      .then((data) => {
        operationPending = false;
        applySnapshot(data);
        return data;
      })
      .catch((error) => {
        operationPending = false;
        if (snapshot) {
          renderState(snapshot);
        }
        setFeedback(readErrorMessage(error), 'error');
        return null;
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
    withOperation(() => invoke(command));
  });

  function setToggle(command, enabled) {
    setFeedback('');
    withOperation(() => invoke(command, { enabled }));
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

  initialize();
})();
