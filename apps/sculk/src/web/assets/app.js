"use strict";
const q = id => document.getElementById(id);
const all = selector => [...document.querySelectorAll(selector)];
const ko = {
  administration:"관리 콘솔", setupToken:"비공개 콘솔의 설정 토큰", adminPassword:"Sculk 관리자 비밀번호",
  overview:"개요", authentication:"인증", rooms:"채팅방", scripts:"스크립트", configuration:"설정", diagnostics:"진단", logout:"로그아웃",
  validation:"호환성 검증 단계", account:"카카오톡 계정 접근",
  accountExplanation:"본인 계정과 명시적으로 승인한 채팅방만 사용하세요. 비밀번호는 현재 실행에서만 사용합니다.",
  email:"계정 이메일", accountPassword:"카카오톡 비밀번호", selectedRoom:"승인한 채팅방 ID", profile:"프로토콜 프로필",
  approveAccount:"설정한 본인 계정에 접근하도록 승인합니다.", approveRoom:"표시된 채팅방의 확인을 승인합니다.",
  connect:"인증 시작", stop:"세션 중지", registerTitle:"기기 등록",
  registerInfo:"승인한 기기인지 확인하세요. 코드가 표시되면 공식 카카오톡 앱에서 등록을 완료하세요.",
  register:"기기 등록 승인", decline:"거절", controlledTests:"검증 및 봇 시작", receive:"메시지 한 건 수신 확인",
  attest:"검증한 프로필 기록", testMessage:"테스트 메시지", review:"전송 내용 확인", sendOnce:"한 번만 전송",
  resolveWrite:"결과 불명 전송 검토 완료", approveWrites:"이번 실행에서 로드된 스크립트가 이 방에 전송하도록 승인합니다.",
  command:"검증할 명령어 (선택)", startRuntime:"봇 시작 또는 명령어 검증", members:"멤버 스냅샷 조회",
  listRooms:"계정 채팅방 조회", roomScope:"최대 16개 방을 선택한 후 인증에서 봇을 시작하세요. 승인된 방은 실행 중에도 켜거나 끌 수 있습니다.",
  listing:"채팅방 목록", files:"스크립트 파일", open:"열기", create:"새 파일", rename:"이름 변경", delete:"삭제",
  filename:"파일명", find:"다음 찾기", save:"저장", validate:"검증", reload:"실행 중인 스크립트 다시 로드",
  accountId:"정확한 계정 ID", appVersion:"앱 버전", osVersion:"OS 버전", apiLevel:"API 레벨", deviceName:"기기 이름",
  mode:"연결 방식", proxyHost:"프록시 호스트", proxyPort:"프록시 포트", publicKey:"독립적으로 신뢰한 RSA 공개키 (PKCS#1 DER)",
  fingerprint:"독립적으로 검증한 SHA-256 지문", endpoints:"승인한 엔드포인트 (줄마다 호스트:포트)",
  approveTrust:"이 공개키를 독립적으로 검증했고 모든 엔드포인트를 승인했습니다.",
  saveProfile:"검증 후 설정 저장", preflight:"네트워크 사전 확인", protocolCommand:"프로토콜 명령", refresh:"새로고침",
  runtimePolicy:"런타임 정책",allowPolicyWrites:"실행 때 별도로 승인한 스크립트 전송을 허용합니다.",
  memberDirectory:"멘션 및 멤버 검색에 필요한 채팅방 멤버 정보 조회를 활성화합니다.",
  prefixPolicy:"선택한 방의 접두사 (줄마다 하나, 비워 두면 기존 설정 유지)",savePolicy:"런타임 정책 저장",
  export:"정제 JSON 내보내기", time:"시각", result:"결과", generation:"연결 세대",
};
const language = { current: navigator.language.startsWith("ko") ? "ko" : "en" };
const original = new Map(all("[data-i]").map(element => [element.dataset.i,element.textContent]));
const text = (en, korean) => language.current === "ko" ? korean : en;
const local = key => (language.current === "ko" && ko[key]) || original.get(key) || key;
let csrf = null, setupRequired = false, view = "overview", editor = { name:null, version:null, dirty:false }, review = null;
let profile = null, status = null, accountView = null, timer = null, polling = false, noticeTimer = null;
let chosenRooms = new Set();

function notify(message) {
  q("notice").textContent = message;
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => { q("notice").textContent = ""; }, 4400);
}
const errors = {
  "administrator-session-required":["Sign in again.","다시 로그인하세요."],
  "request-not-authorized":["Authorization failed. Check your password, setup token and HTTPS origin.","인증에 실패했습니다. 비밀번호, 설정 토큰과 HTTPS 주소를 확인하세요."],
  "retry-after-cooldown":["Too many attempts. Wait before trying again.","시도가 너무 많습니다. 잠시 후 다시 시도하세요."],
  "profile-validation-required":["Validate the private profile first.","먼저 비공개 프로필을 검증하세요."],
  "selected-room-probe-is-not-idle":["Complete the current selected-room operation first.","현재 채팅방 작업을 먼저 완료하세요."],
  "operator-write-policy-denied":["Writes require the host’s live policy and a resolved test-write ledger.","전송을 허용하려면 호스트 정책을 확인하고 전송 결과 불명 상태를 검토하세요."],
  "script-changed-externally-reopen-before-saving":["The script changed on disk. Reopen it before saving.","파일이 외부에서 변경됐습니다. 다시 연 뒤 저장하세요."],
  "complete-identity-room-receive-and-send-tests-first":["Finish identity, room, controlled receive and acknowledged-send tests first.","먼저 계정·방·수신·전송 ACK 검증을 완료하세요."],
  "registered-device-profile-cannot-be-replaced":["This registered device is bound to the current account and profile.","등록된 기기는 현재 계정 및 프로필에 연결돼 있습니다."],
  "invalid-room-scope":["Choose 1–16 listed rooms. Controlled commands must use the verified room.","조회한 채팅방을 1~16개 선택하세요. 명령어 검증은 검증 대상 방만 사용합니다."],
  "room-not-approved":["Room is outside this run's approved scope.","이번 실행에서 승인되지 않은 채팅방입니다."],
  "multi-room-runtime-not-active":["Multi-room runtime is not active.","다중 채팅방 런타임이 실행 중이지 않습니다."],
  "checkpoint-not-configured":["Configure live.checkpoint_dir.","live.checkpoint_dir 설정이 필요합니다."],
  "checkpoint-state-unavailable":["Cannot open durable state. Check permissions, locks, checkpoint integrity and storage.","복구 상태를 열 수 없습니다. 경로 권한, 잠금 파일, 체크포인트 무결성 및 저장소를 확인하세요."],
  "script-setup-failed":["Script compilation or registration failed. Check Scripts diagnostics.","스크립트 컴파일 또는 등록 실패. 스크립트 진단을 확인하세요."],
  "activity-setup-failed":["Activity configuration failed.","활동 통계 설정에 실패했습니다."],
  "invalid-host-configuration":["Invalid sculk.toml configuration.","sculk.toml 설정을 확인하세요."],
  "runtime-setup-worker-failed":["Runtime setup worker failed.","런타임 초기화 작업에 실패했습니다."],
  "profile-attestation-required":["Complete the selected room's validation first.","선택한 채팅방의 검증을 먼저 완료하세요."],
  "test-send-review-missing-or-expired":["Review the exact message again before sending.","보낼 메시지를 다시 확인하세요."],
};
function describe(code) { const pair = errors[code]; return pair ? text(...pair) : String(code || "request-failed"); }
async function api(path, data, anonymous = false) {
  const method = data === undefined ? "GET" : "POST";
  const headers = data === undefined ? {} : {"Content-Type":"application/json"};
  if (!anonymous && csrf && data !== undefined) headers["X-Sculk-CSRF"] = csrf;
  const reply = await fetch(path, {method, headers, credentials:"same-origin", cache:"no-store", redirect:"error",
    signal:AbortSignal.timeout(12000), body:data === undefined ? undefined : JSON.stringify(data)});
  const value = await reply.json();
  if (!reply.ok) {
    if (reply.status === 401 && csrf) showGate().catch(() => {});
    throw new Error(describe(value.error));
  }
  return value;
}
function run(task) { return async event => { event?.preventDefault(); try { await task(event); } catch (error) {notify(error.message);} }; }
function on(id, task, event = "click") { q(id).addEventListener(event,run(task)); }
function ask(en,korean) { return window.confirm(text(en,korean)); }
function fill(node, value) { node.textContent = value ?? "—"; }
function updateLanguage() {
  document.documentElement.lang = language.current;
  all("[data-i]").forEach(node => fill(node,local(node.dataset.i)));
  all("[data-language]").forEach(node => fill(node,text("한국어","English")));
  fill(q("gate-help"),setupRequired
    ? text("Use the single-use token from your private hosting console and set a separate administrator password.","호스팅의 비공개 콘솔에 나온 일회용 토큰으로 별도 관리자 비밀번호를 설정하세요.")
    : text("Sign in with your Sculk administrator password.","Sculk 관리자 비밀번호로 로그인하세요."));
  fill(q("login-button"),setupRequired ? text("Create administrator","관리자 설정") : text("Sign in","로그인"));
  q("find-script").placeholder = text("Find in script","스크립트에서 찾기");
  fill(q("location"),local(view));
  draw();
}
function dropReview() {
  review = null;
  q("review").hidden = true;
  fill(q("review-room"),"");
  fill(q("review-text"),"");
}
async function showGate() {
  csrf = null;
  status = null;
  profile = null;
  accountView = null;
  dropReview();
  clearTimeout(timer);
  q("login").reset();
  q("account").reset();
  q("settings").reset();
  q("source").value = "";
  q("script-name").value = "";
  redrawEditor();
  q("script-list").replaceChildren();
  q("script-errors").replaceChildren();
  q("trace").replaceChildren();
  q("shell").hidden = true;
  q("gate").hidden = false;
  const response = await api("/api/bootstrap",undefined,true);
  setupRequired = response.setup_required;
  q("setup-row").hidden = !setupRequired;
  q("login").elements.setup.required = setupRequired;
  q("login").elements.password.autocomplete = setupRequired ? "new-password" : "current-password";
  updateLanguage();
}
async function enter() {
  const session = await api("/api/session");
  csrf = session.csrf;
  q("gate").hidden = true;
  q("shell").hidden = false;
  await selectView("overview");
  await loadProfile();
  await poll();
}
async function selectView(selected) {
  view = selected;
  all(".view").forEach(section => {section.hidden = section.id !== selected;});
  all("[data-view]").forEach(button => {
    if (button.dataset.view === selected) button.setAttribute("aria-current","page");
    else button.removeAttribute("aria-current");
  });
  fill(q("location"),local(view));
  if (selected === "scripts") await listScripts();
  if (selected === "diagnostics") await loadTrace();
  if (selected === "configuration") {
    await loadProfile();
    q("policy").elements.writes.checked = Boolean(status?.write_policy);
    q("policy").elements.member_directory.checked = Boolean(status?.member_directory);
  }
  if (selected === "rooms" || selected === "authentication") await poll();
}
function row(list,label,value) {
  const div = document.createElement("div"), dt = document.createElement("dt"), dd = document.createElement("dd");
  fill(dt,label); fill(dd,value); div.append(dt,dd); list.append(div);
}
function metric(list,label,value) {
  const div = document.createElement("div"), cap = document.createElement("div"), strong = document.createElement("strong");
  div.className = "metric"; cap.className = "caption"; fill(cap,label); fill(strong,value);
  div.append(cap,strong); list.append(div);
}
const milestones = [
  ["configuration","Configuration","설정"],["server_key","Trusted public key","공개키 검증"],
  ["network_preflight","Network preflight","네트워크 사전 확인"],["https_authentication","Account authentication","계정 인증"],
  ["getconf","GETCONF","GETCONF"],["checkin","CHECKIN","CHECKIN"],["loginlist","LOCO account identity","LOCO 계정 신원"],
  ["selected_room","Selected room verification","선택한 채팅방 확인"],["controlled_message","Controlled message reception","메시지 수신 확인"],
  ["write_acknowledged","Correlated WRITE acknowledgment","전송 ACK"],["bot_command_dispatched","Controlled command dispatch","명령어 실행 확인"],
];
const phases = {
  "awaiting-authorization":["Awaiting authorization","승인 대기"], authenticating:["Authenticating","인증 중"],
  "awaiting-device-approval":["Device approval","기기 승인 대기"], connecting:["Connecting","연결 중"],
  ready:["Selected room verified","선택한 방 확인됨"], running:["Bot active","봇 실행 중"],
  "controlled-command":["Command validation active","명령어 검증 중"],
  disconnected:["Disconnected","연결 종료"], failed:["Failed","실패"], "reauthorization-required":["Reauthorization required","재인증 필요"],
  reconnecting:["Reconnecting","재연결 중"], lagged:["Recovering after queue lag","큐 지연 복구 중"],
};
function draw() {
  if (!status) return;
  const operation = status.operation, stable = operation?.runtime;
  const label = stable?.status === "reconnecting" || stable?.status === "lagged" ? stable.status : operation?.phase || "disconnected";
  fill(q("connection"),phases[label] ? text(...phases[label]) : label);
  q("runtime").replaceChildren();
  metric(q("runtime"),text("Uptime","가동 시간"),`${status.uptime_seconds} s`);
  metric(q("runtime"),text("Resident memory","상주 메모리"),status.rss_kib == null ? "—" : `${(status.rss_kib/1024).toFixed(1)} MiB`);
  metric(q("runtime"),text("Dispatched events","처리한 이벤트"),stable?.generation ? stable.dispatched : "—");
  metric(q("runtime"),text("Active handlers","실행 중인 핸들러"),stable?.generation ? stable.handlers : "—");
  metric(q("runtime"),text("Connection generation","연결 세대"),stable?.generation || "—");
  q("stages").replaceChildren();
  for (const [key,en,korean] of milestones) {
    const value = key === "network_preflight" && status.preflight ? status.preflight : operation?.milestones?.[key] ? "passed" : "not-run";
    row(q("stages"),text(en,korean),value === "passed" ? text("Passed","통과") : value === "not-run" ? text("Pending","대기") : value);
  }
  if (operation?.stage) row(q("stages"),text("Current stage","현재 단계"),operation.stage);
  q("registration").hidden = !(operation?.registration || operation?.challenge_available);
  q("registration-actions").hidden = !operation?.registration;
  fill(q("challenge"),accountView?.challenge || "");
  q("challenge").hidden = !accountView?.challenge || !operation?.challenge_available;
  q("resolve-write").hidden = !status.unresolved_test_write;
  q("receive").disabled = operation?.phase !== "ready" || operation.busy;
  q("attest").disabled = !operation?.milestones?.write_acknowledged || !operation?.milestones?.controlled_message || operation.busy;
  fill(q("last-action"),operation && (operation.action !== "none" || operation.phase === "failed") ? `${operation.action} · ${describe(operation.outcome)}` : "");
  fill(q("active-script"),operation?.running ? `${text("Active handlers","실행 중인 핸들러")} ${stable.handlers} · ${stable.reload_result || status.operation.stage}` : text("Runtime inactive","실행 중인 봇 없음"));
  q("reload-script").disabled = !operation?.running;
  const room = accountView?.selected;
  q("room-details").replaceChildren();
  row(q("room-details"),text("Room ID","채팅방 ID"),room?.id ?? profile?.test_room_id);
  row(q("room-details"),text("Name","이름"),room?.name);
  row(q("room-details"),text("Type","유형"),room?.type);
  row(q("room-details"),text("Members","멤버 수"),room?.member_count);
  row(q("room-details"),text("Verified role","확인된 권한"),room?.role);
  const snapshot = accountView?.snapshot, listing = accountView?.rooms;
  fill(q("snapshot-status"),snapshot ? `${snapshot.complete ? text("Complete","완료") : text("Partial","부분")}: ${snapshot.observed}${snapshot.expected == null ? "" : ` / ${snapshot.expected}`}` : "");
  fill(q("listing-status"),listing ? (listing.complete ? text("Complete snapshot","전체 스냅샷") : `${text("Partial snapshot","부분 조회")} · ${listing.limit || "—"}`) : "");
  if (view === "rooms") {
    q("room-list").replaceChildren();
    const runtimeRooms = accountView?.runtime_rooms || [];
    const listed = new Map((listing?.rooms || []).map(item => [String(item.id), item]));
    if (room?.id) listed.set(String(room.id), {...listed.get(String(room.id)), ...room});
    for (const entry of runtimeRooms) if (!listed.has(entry.id)) listed.set(entry.id, entry);
    fill(q("room-selection-count"),operation?.running
      ? text("Active rooms: ","활성 채팅방: ") + runtimeRooms.filter(item => item.active).length
      : text("Selected rooms: ","선택한 채팅방: ") + chosenRooms.size + " / 16");
    for (const item of listed.values()) {
      const entry = document.createElement("div");
      entry.className = "actions";
      const line = document.createElement("span"), select = document.createElement("button");
      fill(line,`${item.id} · ${item.type ?? "—"} · ${item.member_count ?? "—"}`);
      const id = String(item.id);
      if (item.name) fill(line,`${item.name} · ${id} · ${item.member_count ?? "—"}`);
      const current = runtimeRooms.find(entry => entry.id === id);
      const selected = operation?.running ? Boolean(current?.enabled) : chosenRooms.has(id);
      fill(select,operation?.running
        ? (current?.enabled ? (current.active ? text("Disable","비활성화") : text("Enabling…","활성화 중…")) : text("Enable","활성화"))
        : (selected ? text("Selected · Remove","선택됨 · 해제") : text("Select","선택")));
      select.setAttribute("aria-pressed",String(selected));
      select.disabled = operation?.running ? !current : operation?.phase !== "ready" || Boolean(operation?.busy);
      select.addEventListener("click",run(async () => {
        if (operation?.running) {
          if (!ask("Change this approved room's runtime state?","이 승인된 채팅방의 실행 상태를 변경할까요?")) return;
          await api("/api/runtime/room",{room:id,enabled:!current.enabled,confirm:true});
          await poll();
        } else {
          if (chosenRooms.has(id)) chosenRooms.delete(id);
          else if (chosenRooms.size < 16) chosenRooms.add(id);
          else throw new Error(describe("invalid-room-scope"));
          draw();
        }
      }));
      entry.append(line,select); q("room-list").append(entry);
    }
  }
}
async function poll() {
  if (!csrf || polling) return;
  clearTimeout(timer);
  polling = true;
  try {
    status = await api("/api/status");
    const operation = status.operation;
    if (operation?.owner && (view === "rooms" || operation.challenge_available)) {
      try { accountView = await api("/api/private"); }
      catch { accountView = null; }
    } else if (!operation?.challenge_available) {
      if (accountView) accountView.challenge = null;
      if (!operation?.owner || operation.phase === "disconnected" || operation.phase === "failed") accountView = null;
    }
    draw();
  } finally {
    polling = false;
    if (csrf) timer = setTimeout(() => poll().catch(error => notify(error.message)),document.hidden ? 10000 : 3000);
  }
}
async function loadProfile() {
  const response = await api("/api/profile");
  profile = response.profile;
  fill(q("device-status"),text("Registered local identity","등록된 로컬 기기") + " · " +
    (response.device_identity_present ? text("Present","있음") : text("Unavailable","없음")) +
    " · " + (profile?.profile_validated ? text("Owner attestation recorded","소유자 검증 기록 있음"):text("Owner attestation pending","소유자 검증 대기")));
  if (!profile) return;
  const settings = q("settings").elements;
  for (const name of ["protocol_profile","email","expected_user_id","test_room_id","app_version","os_version","api_level","device_name","connection_mode","tcp_proxy_host","tcp_proxy_port","server_key_sha256"]) {
    settings[name].value = profile[name] ?? "";
  }
  settings.allowed_endpoints.value = (profile.allowed_endpoints || []).map(endpoint => `${endpoint.host}:${endpoint.port}`).join("\n");
  q("account").elements.email.value = profile.email || "";
  q("account").elements.room.value = profile.test_room_id || "";
  fill(q("selected-profile"),profile.protocol_profile || "android-legacy");
  draw();
}
function configResult(value) {
  const output = q("profile-result");
  output.replaceChildren();
  const result = document.createElement("p");
  fill(result,value.ok ? text("Local configuration passed.","로컬 설정 검증을 통과했습니다.") : `${value.stage || ""} · ${value.reason || "invalid"}`);
  output.append(result);
  if (value.issues) {
    const list = document.createElement("ul");
    value.issues.forEach(issue => { const li = document.createElement("li"); fill(li,issue); list.append(li); });
    output.append(list);
  }
}
async function listScripts() {
  const {scripts} = await api("/api/scripts");
  const select = q("script-list");
  select.replaceChildren(...scripts.map(name => { const option = document.createElement("option"); option.value = name; fill(option,name); return option; }));
  if (editor.name && scripts.includes(editor.name)) select.value = editor.name;
}
function redrawEditor() {
  const source = q("source"), highlighted = q("highlight");
  q("line-numbers").textContent = Array.from({length: source.value.split("\n").length},(_,i)=>i+1).join("\n");
  highlighted.replaceChildren();
  // Visual highlighting only. The server compiler reports the actual syntax.
  const pattern = /"(?:\\.|[^"\\\n])*"|#[^\n]*|\b(?:on|command|trigger|options|function|if|else|reply|send|set|add|loop|while|repeat|return|log)\b|\{[^}\n]+\}|\b(?:true|false|[0-9]+)\b/g;
  let offset = 0;
  for (const match of source.value.matchAll(pattern)) {
    highlighted.append(document.createTextNode(source.value.slice(offset,match.index)));
    const span = document.createElement("span");
    span.className = match[0][0] === "#" ? "syntax-comment" : match[0][0] === '"' ? "syntax-string" : /^[{0-9]/.test(match[0]) ? "syntax-value" : "syntax-key";
    fill(span,match[0]); highlighted.append(span);
    offset = match.index + match[0].length;
  }
  highlighted.append(document.createTextNode(source.value.slice(offset) + "\n"));
  syncScroll();
  fill(q("editor-state"),editor.dirty ? text("Unsaved edits","저장하지 않은 변경") : editor.version ? text("Saved","저장됨") : "");
}
function syncScroll() {
  q("highlight").scrollTop = q("source").scrollTop;
  q("highlight").scrollLeft = q("source").scrollLeft;
  q("line-numbers").scrollTop = q("source").scrollTop;
}
async function openScript(name) {
  if (!name || (editor.dirty && !ask("Discard unsaved edits?","저장하지 않은 변경을 버릴까요?"))) return false;
  const script = await api("/api/scripts/open",{name});
  editor = {name:script.name,version:script.version,dirty:false};
  q("script-name").value = script.name;
  q("source").value = script.text;
  redrawEditor();
  return true;
}
function insertText(value) {
  const source = q("source");
  source.setRangeText(value,source.selectionStart,source.selectionEnd,"end");
  editor.dirty = true;
  redrawEditor();
}
async function saveScript() {
  const name = q("script-name").value;
  if (editor.name && editor.version && editor.name !== name) {
    throw new Error(text("Use Rename for an existing file.","기존 파일명은 이름 변경을 사용하세요."));
  }
  const response = await api("/api/scripts/save",{name,text:q("source").value,version:editor.version});
  editor = {name,version:response.version,dirty:false};
  redrawEditor(); await listScripts(); notify(text("Script saved.","스크립트를 저장했습니다."));
}
function jump(line,column) {
  const source = q("source"), lines = source.value.split("\n");
  const start = lines.slice(0,line-1).reduce((total,value)=>total+value.length+1,0) +
    Array.from(lines[line-1] || "").slice(0,column-1).join("").length;
  source.focus(); source.setSelectionRange(start,Math.min(source.value.length,start+1));
  source.scrollTop = Math.max(0,(line-4)*22);
  syncScroll();
}
async function validateScripts() {
  const data = await api("/api/scripts/validate",{confirm:true});
  q("script-errors").replaceChildren();
  if (data.ok) {
    notify(text("Scripts passed validation.","스크립트 검증을 통과했습니다."));
    fill(q("script-errors"),`${text("Registered commands","등록된 명령어")} · ${data.commands.join(", ") || "—"}`);
    return;
  }
  for (const d of data.diagnostics || []) {
    const button = document.createElement("button");
    fill(button,`${d.filename}:${d.line}:${d.column} · ${d.category} · ${d.text}`);
    button.addEventListener("click",run(async () => {
      if (editor.name === d.filename || await openScript(d.filename)) jump(d.line,d.column);
    }));
    q("script-errors").append(button);
  }
  if (data.error) fill(q("script-errors"),data.error);
}
async function loadTrace() {
  const filter = q("diagnostic-filter").value.trim().toUpperCase();
  const data = await api("/api/diagnostics" + (filter ? "?command=" + encodeURIComponent(filter) : ""));
  q("trace").replaceChildren();
  for (const entry of data.entries || []) {
    const tr = document.createElement("tr");
    for (const field of [new Date(entry.time_ms).toLocaleTimeString(),entry.direction,entry.command,entry.status,entry.bytes,entry.elapsed_ms,entry.generation]) {
      const td = document.createElement("td"); fill(td,field); tr.append(td);
    }
    q("trace").append(tr);
  }
  return data;
}

all("[data-language]").forEach(button => button.addEventListener("click",() => { language.current = text("ko","en"); updateLanguage(); }));
all("[data-view]").forEach(button => button.addEventListener("click",run(() => selectView(button.dataset.view))));
on("login",async () => {
  const form = q("login"), password = form.elements.password.value, setup = setupRequired ? form.elements.setup.value : null;
  form.reset();
  await api("/api/login",{password,setup},true);
  await enter();
},"submit");
on("logout",async () => { await api("/api/logout",{confirm:true}); await showGate(); });
on("account",async () => {
  const form = q("account"), e = form.elements;
  const fields = {email:e.email.value,password:e.password.value,room:e.room.value,
    account_approved:e.account_approved.checked,room_approved:e.room_approved.checked};
  e.password.value = ""; e.account_approved.checked = false; e.room_approved.checked = false;
  dropReview(); accountView = null;
  chosenRooms = new Set([fields.room]);
  await api("/api/account/start",fields); await poll();
},"submit");
for (const [id,path] of [
  ["cancel","/api/account/cancel"],["register-yes","/api/account/register"],["receive","/api/test/receive"],
  ["members","/api/rooms/members"],["list-rooms","/api/rooms/list"],["attest","/api/profile/attest"],
  ["validate-config","/api/profile/validate"],["preflight","/api/preflight"],
]) {
  on(id,async () => {
    if (id === "attest" && !ask("Record your owner attestation for this exact profile and room?","이 프로필과 채팅방을 소유자가 검증한 것으로 기록할까요?")) return;
    const result = await api(path,{confirm:true});
    if (id === "validate-config") configResult(result);
    if (id === "attest") await loadProfile();
    await poll();
  });
}
on("register-no",async () => { await api("/api/account/register",{confirm:false}); await poll(); });
on("resolve-write",async () => {
  if (ask("Confirm that you reconciled the uncertain attempt outside Sculk. No message will be sent.","결과가 불명확한 전송을 외부에서 확인했습니까? 메시지를 다시 보내지 않습니다.")) {
    await api("/api/test/resolve",{confirm:true}); await poll();
  }
});
on("send-review",async () => {
  const field = q("send-review").elements.text, message = field.value;
  field.value = ""; dropReview();
  review = await api("/api/test/review",{text:message});
  fill(q("review-room"),review.room); fill(q("review-text"),review.text); q("review").hidden = false;
},"submit");
on("dismiss-review",async () => dropReview());
on("submit-write",async () => {
  if (!review) return;
  const ticket = review.ticket; dropReview(); await api("/api/test/send",{ticket}); await poll();
});
on("activate",async () => {
  const form = q("activate"), writes = form.elements.writes.checked, trigger = form.elements.trigger.value || null;
  const rooms = trigger ? [String(profile.test_room_id)] : [...chosenRooms];
  if (!rooms.length) throw new Error(describe("invalid-room-scope"));
  if (!ask("Activate these rooms with the displayed write scope?\n" + rooms.join("\n"),"표시된 권한으로 다음 채팅방을 활성화할까요?\n" + rooms.join("\n"))) return;
  form.reset();
  await api("/api/runtime/start",{writes,confirm:true,trigger,rooms}); await poll();
},"submit");
on("settings",async () => {
  const e = q("settings").elements, settings = {};
  for (const name of ["protocol_profile","email","expected_user_id","test_room_id","app_version","os_version","api_level","device_name","connection_mode","server_key_sha256"]) {
    settings[name] = e[name].value.trim();
  }
  if (settings.connection_mode === "proxy") {
    settings.tcp_proxy_host = e.tcp_proxy_host.value.trim();
    settings.tcp_proxy_port = Number(e.tcp_proxy_port.value);
  }
  settings.allowed_endpoints = e.allowed_endpoints.value.split("\n").map(line=>line.trim()).filter(Boolean).map(line => {
    const index = line.lastIndexOf(":");
    if (index <= 0) throw new Error(text("Each endpoint needs a host and port.","각 엔드포인트의 호스트와 포트를 입력하세요."));
    return { host:line.slice(0,index),port:Number(line.slice(index+1)) };
  });
  const file = e.key.files[0];
  if (file && file.size > 4096) throw new Error(text("The key exceeds 4096 bytes.","공개키 크기가 4096바이트를 넘었습니다."));
  const key = file ? btoa(String.fromCharCode(...new Uint8Array(await file.arrayBuffer()))) : null;
  const result = await api("/api/profile/save",{settings,key,trust_approved:e.trust_approved.checked});
  configResult(result);
  if (result.ok) {e.key.value = ""; e.trust_approved.checked = false; await loadProfile();}
},"submit");
on("policy",async () => {
  const e=q("policy").elements;
  const prefixes=e.prefixes.value.split("\n").filter(prefix=>prefix.length>0);
  if (!ask("Apply this policy to the configured runtime? Each live run still needs explicit consent.","선택한 런타임에 이 정책을 적용할까요? 실행마다 별도 승인이 필요합니다.")) return;
  await api("/api/runtime/policy",{writes:e.writes.checked,member_directory:e.member_directory.checked,prefixes:prefixes.length?prefixes:null,confirm:true});
  notify(text("Runtime policy saved.","런타임 정책을 저장했습니다.")); await poll();
},"submit");
on("open-script",async () => openScript(q("script-list").value));
on("new-script",async () => {
  if (editor.dirty && !ask("Discard unsaved edits?","저장하지 않은 변경을 버릴까요?")) return;
  editor = {name:null,version:null,dirty:false}; q("script-name").value = ""; q("source").value = ""; redrawEditor(); q("script-name").focus();
});
on("rename-script",async () => {
  if (!editor.version || editor.dirty) throw new Error(text("Open a saved script first.","저장된 스크립트를 먼저 여세요."));
  const to = window.prompt(text("New filename","새 파일명"),editor.name);
  if (!to || to === editor.name) return;
  await api("/api/scripts/rename",{name:editor.name,to,version:editor.version,confirm:true});
  await listScripts(); await openScript(to);
});
on("delete-script",async () => {
  if (!editor.version || !ask(`Delete ${editor.name}?`,`${editor.name} 파일을 삭제할까요?`)) return;
  await api("/api/scripts/delete",{name:editor.name,version:editor.version,confirm:true});
  editor = {name:null,version:null,dirty:false}; q("script-name").value = ""; q("source").value = ""; redrawEditor(); await listScripts();
});
on("save-script",saveScript);
on("validate-script",validateScripts);
on("reload-script",async () => { await api("/api/scripts/reload",{confirm:true}); await poll(); });
on("find-next",async () => {
  const source=q("source"), term=q("find-script").value;
  if (!term) return;
  let at=source.value.indexOf(term,source.selectionEnd);
  if (at<0) at=source.value.indexOf(term);
  if (at<0) {notify(text("No match.","일치하는 내용이 없습니다."));return;}
  const lines=source.value.slice(0,at).split("\n");
  jump(lines.length,Array.from(lines.at(-1)).length+1);source.setSelectionRange(at,at+term.length);
});
q("source").addEventListener("input",()=>{editor.dirty=true;redrawEditor();});
q("source").addEventListener("scroll",syncScroll);
q("source").addEventListener("keydown",event=>{
  if (event.key === "Tab" && !event.shiftKey) {event.preventDefault();insertText("    ");}
  if (event.key === "Enter") {
    const source=q("source"), line=source.value.slice(0,source.selectionStart).split("\n").at(-1);
    const indent=(line.match(/^ */)?.[0] || "") + (line.trimEnd().endsWith(":") ? "    " : "");
    if (indent) {event.preventDefault();insertText("\n"+indent);}
  }
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
    event.preventDefault();saveScript().catch(error=>notify(error.message));
  }
});
on("load-diagnostics",loadTrace);
on("export-diagnostics",async () => {
  const data=await loadTrace(), url=URL.createObjectURL(new Blob([JSON.stringify(data,null,2)],{type:"application/json"}));
  const link=document.createElement("a");
  link.href=url; link.download="sculk-diagnostics.json"; link.click(); setTimeout(()=>URL.revokeObjectURL(url),1000);
});
document.addEventListener("visibilitychange",()=>{if (!document.hidden && csrf) poll().catch(error=>notify(error.message));});
updateLanguage();
enter().catch(()=>showGate().catch(error=>notify(error.message)));
