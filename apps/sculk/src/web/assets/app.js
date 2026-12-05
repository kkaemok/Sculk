"use strict";
const q = id => document.getElementById(id);
const all = selector => [...document.querySelectorAll(selector)];
const ko = {
  administration:"관리 콘솔", setupToken:"비공개 콘솔의 설정 토큰", adminPassword:"Sculk 관리자 비밀번호",
  overview:"개요", authentication:"계정", accountStatus:"인증 상태", rooms:"채팅방", scripts:"스크립트", configuration:"설정", diagnostics:"콘솔", logout:"로그아웃",
  passwordRecovery:"관리자 비밀번호 재설정 토큰 사용", changeAdminPassword:"관리자 비밀번호", currentAdminPassword:"현재 관리자 비밀번호", newAdminPassword:"새 관리자 비밀번호", changePassword:"비밀번호 변경 후 로그아웃",
  validation:"호환성 검증 단계", account:"카카오톡 계정 연결",
  advancedConnection:"고급 연결 설정", connectionSettings:"연결 설정", connectionLocation:"인증 화면에서 계정과 고급 연결 설정을 함께 관리합니다.",
  trustHelp:"선택적인 수동 설정입니다. 일반 로그인에서는 별도 동의를 받아 공개 소스의 고정 키와 기본 프로필을 사용합니다. 현재 서버 호환성은 미검증 상태입니다.",
  resetRoom:"기존 호환성 테스트 대상 초기화", enableWritePolicy:"호스트에서 스크립트 전송 허용",
  compatibilityTests:"고급 진단", compatibilityHelp:"선택 사항입니다. 봇을 시작하는 데 필요한 테스트가 아닙니다.",
  accountExplanation:"본인 계정과 명시적으로 승인한 채팅방만 사용하세요. 비밀번호는 현재 실행에서만 사용합니다.",
  email:"계정 이메일", accountPassword:"카카오톡 비밀번호", selectedRoom:"전송 대상 채팅방 ID", optionalRoom:"채팅방 ID (선택, 로그인 후 선택 가능)", profile:"프로토콜 프로필",
  approveAccount:"설정한 본인 계정에 접근하도록 승인합니다.", approveRoom:"표시된 채팅방의 확인을 승인합니다.",
  connect:"인증 시작", stop:"인증 해제", registerTitle:"기기 등록",
  recoveryHelp:"기록된 사유를 확인하고 공식 카카오톡 앱에서 문제를 해결한 뒤 새 시도를 승인하세요.",
  recoveryConsent:"공식 앱에서 문제를 해결했고 기존 기기로 한 번의 수동 인증을 승인합니다.",
  registrationOfficial:"카카오톡에서 다른 기기를 로그아웃하라고 요청하면 공식 앱에서 등록 기기를 확인하세요. Sculk이 대신 승인할 수 없습니다.",
  registerInfo:"승인한 기기인지 확인하세요. 코드가 표시되면 공식 카카오톡 앱에서 등록을 완료하세요.",
  register:"기기 등록 승인", decline:"취소", controlledTests:"호환성 테스트", receive:"메시지 수신 테스트",
  attest:"테스트 결과 기록", testMessage:"메시지 전송 테스트", review:"테스트 메시지 보내기", sendOnce:"전송",
  resolveWrite:"이전 메시지 전송 결과 확인", approveWrites:"봇의 메시지 전송 허용",
  startRuntime:"봇 시작", stopRuntime:"봇 중지", loadedScripts:"로드된 스크립트", manageScripts:"스크립트 관리", messageText:"메시지", members:"멤버 조회",
  listRooms:"채팅방 새로고침",
  roomIds:"운영 채팅방 ID (선택, 한 줄에 하나)", saveRooms:"채팅방 저장", testTarget:"전송 대상 채팅방", roomSearch:"채팅방 검색",
  operatingRooms:"운영 채팅방", manageRooms:"채팅방 관리", listing:"채팅방 목록", files:"스크립트 파일", open:"열기", create:"새 파일", rename:"이름 변경", delete:"삭제",
  filename:"파일명", find:"다음 찾기", save:"저장", validate:"검증", reload:"실행 중인 스크립트 다시 로드",
  accountId:"확인된 계정 ID", appVersion:"앱 버전", osVersion:"OS 버전", apiLevel:"API 레벨", deviceName:"기기 이름",
  mode:"연결 방식", proxyHost:"프록시 호스트", proxyPort:"프록시 포트", publicKey:"독립적으로 신뢰한 RSA 공개키 (PKCS#1 DER)",
  fingerprint:"독립적으로 검증한 SHA-256 지문", endpoints:"승인한 고정 엔드포인트 (줄마다 호스트:포트)",
  followAssigned:"인증된 서버의 동적 주소 사용 (Android Tablet / Direct TCP, 공인 IPv4만)",
  assignedHelp:"자동 주소 사용 시 Booking 주소만 입력하면 됩니다. CHECKIN과 채팅 서버는 인증된 이전 단계에서 받아오며 공개키 및 TLS 검증은 유지합니다.",
  approveTrust:"공개키를 검증했고 선택한 연결 정책을 승인합니다.",
  saveProfile:"검증 후 설정 저장", preflight:"네트워크 사전 확인", protocolCommand:"프로토콜 명령", refresh:"새로고침",
  kickPermissions:"강퇴 권한",kickHelp:"채팅방과 관리자를 지정하면 해당 방에서만 강퇴 명령을 사용할 수 있습니다. 봇 계정에는 방장 또는 부방장 권한이 필요합니다.",memberSearch:"닉네임 검색",kickMember:"관리자",grantKick:"강퇴 권한 부여",
  runtimePolicy:"런타임 정책",allowPolicyWrites:"실행 때 별도로 승인한 스크립트 전송을 허용합니다.",
  memberDirectory:"멘션 및 멤버 검색에 필요한 채팅방 멤버 정보 조회를 활성화합니다.",
  prefixPolicy:"선택한 방의 접두사 (줄마다 하나, 비워 두면 기존 설정 유지)",savePolicy:"런타임 정책 저장",
  workspace:"작업 공간", administrator:"관리자", localPanel:"로컬 패널",
  overviewDescription:"봇, 계정 세션, 운영 채팅방을 관리합니다.",
  diagnosticsDescription:"실행 기록을 확인하고 Sculk 관리 명령을 실행합니다.",
  roomsDescription:"승인한 채팅방을 선택하고 운영 상태를 관리합니다.",
  scriptsDescription:"Sculk 스크립트를 편집하고 검증한 뒤 다시 로드합니다.",
  authenticationDescription:"계정 인증과 연결은 봇 실행과 별개입니다.",
  configurationDescription:"패널 환경과 런타임 정책을 관리합니다.",
  recentActivity:"런타임 콘솔", openConsole:"콘솔 열기 ↗", sanitizedActivity:"정제된 활동 기록",
  health:"세션 상태", healthDetails:"상세 정보 ↗", roomTitle:"채팅방", roomMembers:"멤버", roomState:"상태", roomEnabled:"활성",
  activityTitle:"런타임 활동", filterEvents:"이벤트 검색", severity:"심각도", allLevels:"전체 수준", levelInfo:"정보", levelWarning:"경고", levelError:"오류",
  clearView:"화면 지우기", autoScroll:"자동 스크롤", sculkCommand:"Sculk 명령", execute:"실행",
  consoleHint:"↑/↓로 기록을 탐색하고 Tab으로 완성하세요. 비밀번호는 계정 또는 설정 화면에서 입력하세요.",
  protocolTrace:"프로토콜 추적", explorer:"탐색기", scriptSource:"스크립트 소스", findSource:"스크립트에서 찾기", problems:"문제 및 출력",
  appearance:"패널 환경", theme:"테마", dark:"어둡게", light:"밝게", language:"언어",
  export:"정제 JSON 내보내기", time:"시각", result:"결과", generation:"연결 세대",
};
function preference(key, value) {
  try {
    if (value !== undefined) localStorage.setItem(key,value);
    return localStorage.getItem(key);
  } catch { return null; }
}
const language = { current: preference("sculk-language") === "ko" || (!preference("sculk-language") && navigator.language.startsWith("ko")) ? "ko" : "en" };
let theme = preference("sculk-theme") === "light" ? "light" : "dark";
let journal = [], journalCursor = 0, consoleClear = 0, consoleOutput = [], commandHistory = [], commandIndex = 0;
let commandCatalog = [], commandBusy = false, activityRevision = 0;
let scriptFiles = [];
const original = new Map([
  ["filterEvents","Filter events"],["severity","Severity"],["sculkCommand","Sculk command"],
  ["roomSearch","Search rooms"],["scriptSource","Script source"],["findSource","Find in script"],
  ...all("[data-i]").map(element => [element.dataset.i,element.textContent]),
]);
const text = (en, korean) => language.current === "ko" ? korean : en;
const local = key => (language.current === "ko" && ko[key]) || original.get(key) || key;
let releaseStatus = null, releaseResult = null, releaseBusy = false;
let csrf = null, setupRequired = false, view = "overview", editor = { name:null, version:null, dirty:false }, review = null;
let profile = null, status = null, accountView = null, timer = null, polling = false, noticeTimer = null;
let originalIdentityMissing = false, reviewRevision = null;
let authReport = null, authSubmitting = false, authNotice = null, authStale = false, awaitedAttempt = null, awaitingReview = false, accountRefresh = 0;
let chosenRooms = new Set(), selectionInitialized = false, savedRooms = [], roomUpdating = false;
let kickPolicy = null, kickSaving = false, kickRequestedRoom = null, kickLoading = false, kickMemberError = null;

function notify(message) {
  q("notice").textContent = message;
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => { q("notice").textContent = ""; }, 4400);
}
const errors = {
  "another-console-command-is-in-progress":["Another console command is running. Wait for it to finish.","다른 콘솔 명령이 실행 중입니다. 완료 후 다시 실행하세요."],
  "update-unavailable":["The update could not be verified or staged. Check the deployment configuration and network, or review the hosting console.","업데이트를 확인하거나 준비하지 못했습니다. 배포 설정과 네트워크 또는 호스팅 콘솔을 확인하세요."],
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

  "administrator-session-required":["Sign in again.","다시 로그인하세요."],
  "request-not-authorized":["Authorization failed. Check your password, setup token and HTTPS origin.","인증에 실패했습니다. 비밀번호, 설정 토큰과 HTTPS 주소를 확인하세요."],
  "administrator-authentication-cooldown":["The panel administrator sign-in is rate limited locally. Wait before signing in again.","관리자 로그인 간격 제한입니다. 잠시 후 패널에 다시 로그인하세요."],
  "administrator-authentication-in-progress":["An administrator sign-in or password change is already running.","관리자 로그인 또는 비밀번호 변경이 진행 중입니다."],
  "request-uncertain":["The panel did not receive a usable response. Check status before retrying.","패널이 응답을 확인하지 못했습니다. 다시 시도하기 전에 상태를 확인하세요."],
  "profile-validation-required":["Validate the private profile first.","먼저 비공개 프로필을 검증하세요."],
  "profile-attestation-required":["Complete the compatibility checks before enabling continuous writes.","연속 전송 실행 전에 호환성 테스트를 완료하세요."],
  "reference-preset-only-for-first-setup":["A profile already exists. Use advanced settings.","저장된 프로필이 있습니다. 고급 설정을 이용하세요."],
  "selected-room-probe-is-not-idle":["Complete the current selected-room operation first.","현재 채팅방 작업을 먼저 완료하세요."],
  "operator-write-policy-denied":["Writes require the host’s live policy and a resolved test-write ledger.","전송을 허용하려면 호스트 정책을 확인하고 전송 결과 불명 상태를 검토하세요."],
  "script-changed-externally-reopen-before-saving":["The script changed on disk. Reopen it before saving.","파일이 외부에서 변경됐습니다. 다시 연 뒤 저장하세요."],
  "complete-identity-room-receive-and-send-tests-first":["Finish identity, room, controlled receive and acknowledged-send tests first.","먼저 계정·방·수신·전송 ACK 검증을 완료하세요."],
  "registered-device-profile-cannot-be-replaced":["This registered device is bound to the current account and profile.","등록된 기기는 현재 계정 및 프로필에 연결돼 있습니다."],
  "test-send-review-missing-or-expired":["Review the exact message again before sending.","보낼 메시지를 다시 확인하세요."],
};
function describe(code) { const pair = errors[code]; return pair ? text(...pair) : String(code || "request-failed"); }
async function api(path, data, anonymous = false, timeout = 12000) {
  const method = data === undefined ? "GET" : "POST";
  const headers = data === undefined ? {} : {"Content-Type":"application/json"};
  if (!anonymous && csrf && data !== undefined) headers["X-Sculk-CSRF"] = csrf;
  let reply, value;
  try {
  reply = await fetch(path, {method, headers, credentials:"same-origin", cache:"no-store", redirect:"error",
    signal:AbortSignal.timeout(timeout), body:data === undefined ? undefined : JSON.stringify(data)});
  value = await reply.json();
  } catch {
    throw Object.assign(new Error(describe("request-uncertain")),{code:"request-uncertain"});
  }
  if (!reply.ok) {
    if (reply.status === 401 && csrf) showGate().catch(() => {});
    const code = typeof value?.error === "string" ? value.error : "request-uncertain";
    throw Object.assign(new Error(describe(code)),{code});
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
  all("[data-placeholder]").forEach(node => {node.placeholder = local(node.dataset.placeholder);});
  all("[data-label]").forEach(node => node.setAttribute("aria-label",local(node.dataset.label)));
  q("language-select").value = language.current;
  applyTheme(); syncPasswordVisibility(); renderFileList(); renderActivity();
  fill(q("gate-help"),setupRequired
    ? text("Use the single-use token from your private hosting console and set a separate administrator password.","호스팅의 비공개 콘솔에 나온 일회용 토큰으로 별도 관리자 비밀번호를 설정하세요.")
    : text("Sign in with your Sculk administrator password.","Sculk 관리자 비밀번호로 로그인하세요."));
  fill(q("login-button"),setupRequired ? text("Create administrator","관리자 설정") : text("Sign in","로그인"));
  fill(q("location"),local(view));
  draw();
  if (view === "configuration") drawRelease();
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
  releaseStatus = null; releaseResult = null; fill(q("update-result"),"");
  originalIdentityMissing = false; reviewRevision = null;
  authReport = null; authNotice = null; authStale = false; awaitedAttempt = null; awaitingReview = false;
  ++accountRefresh;
  profile = null;
  accountView = null;
  chosenRooms.clear(); selectionInitialized = false; roomUpdating = false;
  kickPolicy = null; kickSaving = false; kickRequestedRoom = null; kickLoading = false; kickMemberError = null; q("kick-permission").reset(); q("kick-rules").replaceChildren();
  dropReview();
  clearTimeout(timer);
  q("login").reset();
  q("change-password").reset();
  q("account").reset();
  q("settings").reset();
  q("source").value = "";
  q("script-name").value = "";
  redrawEditor();
  scriptFiles = [];
  editor = {name:null,version:null,dirty:false};
  renderFileList();
  q("script-errors").replaceChildren();
  q("trace").replaceChildren();
  ++activityRevision;
  journal = []; journalCursor = 0; consoleClear = 0; consoleOutput = []; commandHistory = []; commandIndex = 0; commandCatalog = [];
  q("console-form").reset(); q("activity-search").value = ""; q("activity-level").value = "";
  renderActivity(); showSuggestions(); syncPasswordVisibility(false);
  q("shell").hidden = true;
  q("gate").hidden = false;
  const response = await api("/api/bootstrap",undefined,true);
  setupRequired = response.setup_required;
  q("password-recovery").hidden = setupRequired || !response.recovery_available;
  q("setup-row").hidden = !setupRequired;
  q("login").elements.setup.required = setupRequired;
  q("login").elements.password.autocomplete = setupRequired ? "new-password" : "current-password";
  updateLanguage();
}
function drawRelease() {
  fill(q("check-update"),text("Check for update","업데이트 확인"));
  fill(q("stage-update"),text("Stage for restart","다음 시작에 적용"));
  fill(q("release-status").previousElementSibling.querySelector("h2"),text("Updates","업데이트"));
  const installed = releaseStatus?.installed || status?.build?.version;
  const next = releaseStatus?.pending || releaseResult?.available;
  fill(q("overview-release"),[installed,next && (releaseStatus?.pending ? text("Pending restart","재시작 대기") : text("Update","업데이트")) + " " + next].filter(Boolean).join(" · "));
  if (view !== "configuration") return;
  const list = q("release-status");
  const signature = JSON.stringify([releaseStatus,releaseResult,status?.build,language.current,releaseBusy]);
  if (list.dataset.signature === signature) return;
  list.dataset.signature = signature;
  list.replaceChildren();
  for (const [label,value] of [
    [text("Installed version","설치된 버전"),releaseStatus?.installed || status?.build?.version],
    [text("Running version","실행 중인 버전"),releaseStatus?.installed && releaseStatus.installed !== status?.build?.version ? status?.build?.version : null],
    [text("Release channel","릴리스 채널"),releaseStatus?.channel || status?.build?.channel],
    [text("Automatic updates","자동 업데이트"),releaseStatus?.managed
      ? (releaseStatus.auto ? text("Enabled","켜짐") : text("Paused","중지됨")) : null],
    [text("Version pin","버전 고정"),releaseStatus?.pin],
    [text("Available version","사용 가능 버전"),releaseStatus?.managed
      ? (releaseResult ? releaseResult.available || text("Current","최신") : text("Not checked","확인 전")) : null],
    [text("Pending restart","재시작 대기"),releaseStatus?.pending],
  ]) {
    if (value == null) continue;
    const row = document.createElement("div");
    const term = document.createElement("dt"), info = document.createElement("dd");
    fill(term,label); fill(info,value); row.append(term,info); list.append(row);
  }
  const blocked = releaseBusy || !releaseStatus?.managed;
  q("check-update").disabled = blocked;
  q("stage-update").disabled = blocked || releaseStatus?.held || !releaseResult?.available || releaseResult?.staged;
}
async function loadRelease() {
  try { releaseStatus = await api("/api/update"); }
  catch { releaseStatus = null; }
  drawRelease();
}
async function requestUpdate(apply) {
  if (releaseBusy) return;
  releaseBusy = true;
  drawRelease();
  try {
    releaseResult = await api(apply ? "/api/update/apply" : "/api/update/check",{},false,70000);
    await loadRelease();
    fill(q("update-result"),releaseResult.staged
      ? text("Verified update staged. Restart to activate it.","검증된 업데이트가 준비됐습니다. 활성화하려면 재시작하세요.")
      : releaseResult.available ? text("Verified update available.","검증된 업데이트가 있습니다.")
      : text("Sculk is up to date.","최신 버전입니다."));
  } catch (error) {
    await loadRelease();
    fill(q("update-result"),error.message);
  } finally {
    releaseBusy = false;
    drawRelease();
  }
}
q("check-update").onclick = () => requestUpdate(false);
q("stage-update").onclick = () => requestUpdate(true);

async function enter() {
  releaseStatus = null;
  releaseResult = null;
  const session = await api("/api/session");
  csrf = session.csrf;
  q("gate").hidden = true;
  q("shell").hidden = false;
  try { await loadProfile(); } catch (error) { authNotice = error.code || "private-profile-unavailable"; }
  await refreshAccount();
  const current = authReport?.operation;
  await selectView(profile && !authReport?.recovery?.intervention &&
    !(current?.pending && (!current.milestones?.loginlist || current.registration || current.challenge_available))
    ? "overview" : "authentication");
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
  draw();
  if (selected === "scripts" || selected === "overview") await listScripts();
  if (selected === "overview") await loadRelease();
  if (selected === "overview" || selected === "diagnostics") await loadActivity();
  if (selected === "diagnostics" && !commandCatalog.length) {
    const result = await api("/api/console/commands");
    commandCatalog = result.commands.map(command => "sculk " + command);
    showSuggestions();
  }
  if (selected === "configuration") {
    await loadRelease();
    await loadProfile();
    q("policy").elements.writes.checked = Boolean(status?.write_policy);
    q("policy").elements.member_directory.checked = Boolean(status?.member_directory);
    kickPolicy = await api("/api/permissions/kick");
    await poll();
    draw();
    drawRelease();
  }
  if (selected === "authentication") { drawAccount(); await refreshAccount(); }
  if (["rooms","authentication","overview"].includes(selected)) await poll();
}
function row(list,label,value) {
  const div = document.createElement("div"), dt = document.createElement("dt"), dd = document.createElement("dd");
  fill(dt,label); fill(dd,value); div.append(dt,dd); list.append(div);
}
function metric(list,label,value,detail) {
  const div = document.createElement("div"), cap = document.createElement("div"), strong = document.createElement("strong");
  div.className = "metric"; cap.className = "caption"; fill(cap,label); fill(strong,value);
  const small = document.createElement("small"); fill(small,detail);
  div.append(cap,strong,small); list.append(div);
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
  "awaiting-device-approval":["Sculk registration consent","패널 등록 동의 대기"],
  "requesting-device-code":["Requesting a device code","기기 승인 코드 요청 중"],
  "awaiting-device-confirmation":["Official app confirmation","공식 앱 확인 대기"], connecting:["Connecting","연결 중"],
  "listing-rooms":["Listing account rooms","채팅방 조회 중"], "awaiting-room-selection":["Choose a room","채팅방 선택 대기"],
  ready:["Account connected","계정 연결 완료"], running:["Bot active","봇 실행 중"],
  "controlled-command":["Command validation active","명령어 검증 중"],
  disconnected:["Disconnected","연결 종료"], failed:["Failed","실패"], "reauthorization-required":["Reauthorization required","재인증 필요"],
  "room-verification-required":["Saved room verification required","저장된 채팅방 확인 필요"],
  reconnecting:["Reconnecting","재연결 중"], lagged:["Recovering after queue lag","큐 지연 복구 중"],
};
function draw() {
  drawAccount();
  if (!status) return;
  const operation = status.operation, stable = operation?.runtime;
  const label = stable?.status === "reconnecting" || stable?.status === "lagged" ? stable.status : operation?.phase || "disconnected";
  fill(q("connection"),phases[label] ? text(...phases[label]) : label);
  const running = Boolean(operation?.running);
  const connected = Boolean(operation?.milestones?.loginlist && operation.pending && !["connecting","reconnecting","lagged","failed","reauthorization-required","disconnected"].includes(label));
  q("connection-wrap").className = "tiny " + (connected ? "good" : authReport?.recovery?.state === "blocked" ? "warn" : "muted");
  fill(q("account-connection"),connected ? text("Authorized","승인됨") : text("Disconnected","연결 종료"));
  q("account-connection").className = q("connection-wrap").className;

  if (view === "overview") {
    const uptime = status.uptime_seconds;
    const duration = [Math.floor(uptime/3600),Math.floor(uptime/60)%60,uptime%60].map(part=>String(part).padStart(2,"0")).join(":");
    q("runtime").replaceChildren();
    metric(q("runtime"),text("Process uptime","프로세스 가동 시간"),duration,text("Elapsed time","경과 시간"));
    metric(q("runtime"),text("Resident memory","상주 메모리"),status.rss_kib == null ? "—" : `${(status.rss_kib/1024).toFixed(1)} MiB`,text("Process RSS","프로세스 RSS"));
    metric(q("runtime"),text("Events","이벤트"),stable?.generation ? stable.dispatched : "—",text("Dispatched","처리한 이벤트"));
    metric(q("runtime"),text("Operating rooms","운영 채팅방"),
      running && accountView?.runtime_rooms ? accountView.runtime_rooms.filter(room=>room.active).length : running ? "—" : 0,
      text("Active rooms","실행 중인 채팅방"));
    fill(q("overview-bot"),running ? text("■ Bot running","■ 봇 실행 중") : text("■ Bot stopped","■ 봇 중지됨"));
    q("overview-bot").className = running ? "good" : "muted";
    fill(q("overview-account"),text("KakaoTalk","카카오톡") + " / " + q("account-connection").textContent);
    const loaded = running ? stable?.scripts?.length : 0;
    fill(q("overview-scripts"),(loaded ?? "—") + text(" scripts loaded","개 스크립트 로드됨"));
  }
  if (view === "overview" || view === "authentication") {
    const health = q(view === "overview" ? "overview-health" : "account-health");
    health.replaceChildren();
    row(health,text("Account","계정"),q("account-connection").textContent);
    row(health,text("Transport","연결 상태"),q("connection").textContent);
    row(health,text("Bot runtime","봇 런타임"),running ? text("Active","실행 중") : text("Stopped","중지됨"));
    const heartbeat = operation?.heartbeat;
    row(health,text("Last heartbeat","마지막 하트비트"),heartbeat
      ? [heartbeat.elapsed_ms == null ? null : heartbeat.elapsed_ms + " ms",heartbeat.status].filter(Boolean).join(" · ") : null);
    row(health,text("Session generation","세션 세대"),operation?.generation || stable?.generation || "—");
    row(health,text("Recovery","복구 상태"),authReport?.recovery?.state);
    row(health,text("Recovery attempts","복구 시도"),operation?.reconnect_attempts);
    row(health,text("Active handlers","활성 핸들러"),stable?.generation ? stable.handlers : null);
    row(health,text("Failed invocations","호출 실패"),stable?.failed_invocations);
    row(health,text("Uncertain outbound operations","결과 불명 전송"),stable?.uncertain_writes);
    const invocation = stable?.last_invocation_failure;
    if (invocation) {
      row(health,text("Last invocation failure","최근 호출 실패"),
        `${invocation.filename}:${invocation.line}:${invocation.column} · ${invocation.handler} · ${invocation.category} · ${invocation.reason} · ${invocation.elapsed_ms}/${invocation.deadline_ms} ms`);
    }
    const outbound = stable?.last_outbound_issue;
    if (outbound) {
      row(health,text("Last outbound issue","최근 전송 문제"),
        [outbound.stage,outbound.reason,outbound.server_status].filter(value=>value != null).join(" · "));
    }
  }
  drawRelease();
  q("stages").replaceChildren();
  for (const [key,en,korean] of milestones) {
    const value = key === "network_preflight" && status.preflight ? status.preflight : operation?.milestones?.[key] ? "passed" : "not-run";
    row(q("stages"),text(en,korean),value === "passed" ? text("Passed","통과") : value === "not-run" ? text("Pending","대기") : value);
  }
  if (operation?.stage) row(q("stages"),text("Current stage","현재 단계"),operation.stage);
  if (operation?.phase === "failed" || operation?.phase === "reauthorization-required") {
    row(q("stages"),text("Failure reason","실패 원인"),operation.outcome);
    if (operation.denied_port != null) row(q("stages"),text("Denied port","거부된 포트"),operation.denied_port);
    if (operation.server_status != null) row(q("stages"),text("Server status","서버 상태 코드"),operation.server_status);
    if (operation.http_status != null) row(q("stages"),text("HTTP status","HTTP 상태 코드"),operation.http_status);
  }
  const inRegistration = operation?.owner && (operation.registration || operation.challenge_available || operation.phase === "requesting-device-code");
  q("registration").hidden = !inRegistration;
  q("registration-actions").hidden = !operation?.registration;
  const code = view === "authentication" && operation?.challenge_available ? accountView?.challenge : null;
  fill(q("challenge"),code || "");
  q("challenge").hidden = !code;
  fill(q("registration-step"),operation?.registration
    ? text("Authorize Sculk to request one registration code for this device.","이 기기에 사용할 등록 코드 요청을 Sculk에 승인하세요.")
    : operation?.challenge_available
      ? text("Enter the code in the official KakaoTalk app and complete its device prompts.","공식 카카오톡 앱에 코드를 입력하고 기기 안내를 완료하세요.")
      : text("Requesting a code from the provider.","제공자에게 코드를 요청하고 있습니다."));
  const seconds = operation?.registration ? operation.registration_seconds : operation?.challenge_seconds;
  fill(q("registration-window"),seconds == null ? "" :
    (operation.registration ? text("Panel consent time remaining","패널 동의 남은 시간")
      : text("Confirmation window, up to","공식 앱 확인 가능 시간, 최대")) + " · " + seconds + " s");
  q("resolve-write").hidden = !status.unresolved_test_write;
  q("controlled-tests").hidden = false;
  const ready = operation?.phase === "ready" && operation.owner && !operation.busy;
  const pending = operation && !["failed","disconnected","reauthorization-required"].includes(operation.phase);
  q("reset-room").hidden = !profile?.test_room_id || Boolean(pending);
  q("activate").elements.writes.disabled = !ready;
  fill(q("activation-note"), running
    ? text("Bot is running.","봇이 실행 중입니다.")
    : status.unresolved_test_write
      ? text("Confirm the previous test send before enabling replies.","이전 테스트 메시지가 전송되었는지 먼저 확인하세요.")
      : ready ? text("Connected. Start the bot when ready.","카카오톡 연결 완료. 봇을 시작할 수 있습니다.")
      : pending ? text("Connecting to KakaoTalk…","카카오톡 연결 중…")
      : text("Connect your KakaoTalk account and select a room.","인증 메뉴에서 카카오톡에 로그인하고 채팅방을 선택하세요."));
  q("start-runtime").hidden = running;
  q("stop-runtime").hidden = !running;
  q("stop-runtime").disabled = !running || !operation?.owner;
  q("bot-reload").disabled = !running;
  fill(q("loaded-scripts"),running ? (stable.scripts?.join(", ") || text("Loading…","로드 중…")) : text("Bot stopped","봇 중지됨"));
  if (status.unresolved_test_write) { q("controlled-tests").open = true; q("compatibility-tests").open = true; }
  q("receive").disabled = operation?.phase !== "ready" || operation.busy;
  q("members").disabled = operation?.phase !== "ready" || operation.busy;
  q("list-rooms").disabled = !operation?.owner || !["ready","awaiting-room-selection","room-verification-required"].includes(operation?.phase) || operation.busy;
  q("send-review").querySelector("button").disabled = !["ready","running"].includes(operation?.phase) || operation.busy || status.unresolved_test_write;
  q("start-runtime").disabled = !ready || !chosenRooms.size || roomUpdating || status.unresolved_test_write;
  q("attest").disabled = !operation?.milestones?.write_acknowledged || !operation?.milestones?.controlled_message || operation.busy;
  const actionNames = {"bot-start":text("Bot start","봇 시작"),"bot-stop":text("Bot stop","봇 중지"),send:text("Test message","메시지 전송 테스트"),receive:text("Receive test","수신 테스트")};
  const outcomeNames = {passed:text("Success","성공"),acknowledged:text("Sent","전송 완료"),stopped:text("Stopped","중지됨"),"script-compilation-failed":text("Script error. Check Scripts.","스크립트 오류. 스크립트 메뉴에서 검증하세요."),"room-sync-schema-unsupported":text("Room synchronization format unsupported","채팅방 동기화 응답 형식 미지원"),"checkpoint-directory-unavailable":text("Checkpoint directory unavailable","체크포인트 폴더 접근 실패"),"bot-setup-or-runtime-failed":text("Bot failed to start or run. See diagnostics.","봇 실행 실패. 진단 메뉴를 확인하세요.")};
  fill(q("last-action"),operation?.action !== "none" && operation ? `${actionNames[operation.action] || operation.action} · ${outcomeNames[operation.outcome] || describe(operation.outcome)}` : "");
  fill(q("active-script"),operation?.running ? `${text("Active handlers","실행 중인 핸들러")} ${stable.handlers} · ${stable.reload_result || status.operation.stage}` : text("Runtime inactive","실행 중인 봇 없음"));
  q("reload-script").disabled = !operation?.running;
  const room = accountView?.selected, listing = accountView?.rooms, runtimeRooms = accountView?.runtime_rooms || [];
  const listed = new Map((listing?.rooms || []).map(item => [String(item.id), item]));
  if (room?.id) {
    const id = String(room.id), listedRoom = listed.get(id) || {};
    listed.set(id,{...listedRoom,...room,name:room.name || listedRoom.name});
  }
  for (const entry of runtimeRooms) if (!listed.has(entry.id)) listed.set(entry.id, entry);
  for (const id of savedRooms) if (!listed.has(id)) listed.set(id,{id,unverified:true});
  const labelFor = item => item.name || text("Room ","채팅방 ") + item.id;
  const operatingIds = new Set(running ? runtimeRooms.map(item => String(item.id)) : chosenRooms);
  const runtimeById = new Map(runtimeRooms.map(item => [String(item.id),item]));
  const enabledCount = running ? runtimeRooms.filter(item => item.enabled).length : chosenRooms.size;
  const activeCount = runtimeRooms.filter(item => item.active).length;
  const limit = status.room_limit;
  const counts = running
    ? text("Running ","실행 중 ") + activeCount + " / " + enabledCount + text(" enabled","개 활성화") + (limit ? " · " + text("Limit ","한도 ") + limit : "")
    : text("Selected ","선택 ") + enabledCount + " / " + (limit ?? "—");
  q("nav-room-count").hidden = !listing;
  fill(q("nav-room-count"),listing ? (listing.rooms || []).length : null);
  fill(q("overview-room-count"),counts);
  fill(q("room-selection-count"),counts);
  const selectedFor = id => running ? Boolean(runtimeById.get(id)?.enabled) : chosenRooms.has(id);
  const sorted = [...listed.values()].sort((a,b) => Number(selectedFor(String(b.id))) - Number(selectedFor(String(a.id))) || labelFor(a).localeCompare(labelFor(b),language.current) || String(a.id).localeCompare(String(b.id)));
  function renderRooms(container, items, emptyText) {
    const signature = JSON.stringify([items, runtimeRooms, [...chosenRooms], roomUpdating, language.current, running,
      operation?.owner, operation?.busy, operation?.phase, limit, emptyText]);
    if (container.dataset.signature === signature) return;
    container.dataset.signature = signature;
    const entries = document.createDocumentFragment();
    for (const item of items) {
      const id = String(item.id), current = runtimeById.get(id);
      const discovery = operation?.phase === "awaiting-room-selection";
      const selected = selectedFor(id);
      const entry = document.createElement("tr"), info = document.createElement("td"), state = document.createElement("td");
      const icon = document.createElement("span"), title = document.createElement("span"), members = document.createElement("td");
      const controls = document.createElement("td"), toggle = document.createElement("input");
      icon.className = "roomicon"; icon.setAttribute("aria-hidden","true"); fill(icon,"#");
      title.className = "room-name"; title.title = [id,item.type].filter(Boolean).join(" · "); fill(title,labelFor(item));
      members.className = "muted"; fill(members,item.member_count);
      state.className = current?.active ? "good" : "muted";
      const dot = document.createElement("i"); dot.className = "dot"; dot.setAttribute("aria-hidden","true");
      state.append(dot, current?.active ? text("Active","실행 중")
        : item.unverified ? text("Unverified","미확인")
        : discovery ? text("Verify","확인")
        : selected ? text("Selected","선택됨") : text("Off","꺼짐"));
      toggle.type = "checkbox"; toggle.className = "room-switch"; toggle.checked = selected;
      toggle.setAttribute("role","switch"); toggle.setAttribute("aria-label",labelFor(item));
      toggle.disabled = roomUpdating || !operation?.owner || Boolean(operation?.busy) ||
        (running ? !current : item.unverified || !["ready","awaiting-room-selection"].includes(operation?.phase));
      toggle.addEventListener("change",run(async () => {
        const enabled = toggle.checked, next = new Set(chosenRooms);
        if (roomUpdating) { draw(); return; }
        if (!running && enabled && !next.has(id) && Number.isInteger(limit) && next.size >= limit) { draw(); throw new Error(describe("invalid-room-scope")); }
        if (enabled) next.add(id); else next.delete(id);
        roomUpdating = true;
        draw();
        try {
          if (discovery) {
            if (!enabled || !ask("Verify this room? " + labelFor(item),"이 채팅방을 확인할까요? " + labelFor(item))) return;
            await api("/api/rooms/select",{room:id,confirm:true});
          } else if (running) {
            await api("/api/runtime/room",{room:id,enabled,confirm:true});
          }
          chosenRooms = next;
          selectionInitialized = true;
          if (!running) {
            await api("/api/rooms/preferences",{rooms:[...next]});
            savedRooms = [...next];
          }
          await poll();
        } finally {
          roomUpdating = false;
          draw();
        }
      }));
      info.append(icon,title); controls.append(toggle); entry.append(info,members,state,controls); entries.append(entry);
    }
    if (!items.length) {
      const tr = document.createElement("tr"), td = document.createElement("td");
      td.colSpan = 4; td.className = "room-name muted"; fill(td,emptyText); tr.append(td); entries.append(tr);
    }
    container.replaceChildren(entries);
  }
  if (view === "overview") renderRooms(q("operating-rooms"),sorted.filter(item => operatingIds.has(String(item.id))),text("No operating rooms selected. Open room management to select rooms.","선택한 운영 채팅방이 없습니다. 채팅방 관리에서 선택하세요."));
  if (view === "configuration") drawKickPermissions(listed,operation);
  const target = q("send-review").elements.room;
  const previousTarget = target.value;
  const targets = [...listed.values()].filter(item => operation?.running
    ? runtimeRooms.some(entry => entry.id === String(item.id) && entry.test_allowed)
    : operation?.phase === "ready" && !item.unverified);
  target.replaceChildren();
  for (const item of targets) {
    const option = document.createElement("option");
    option.value = String(item.id);
    fill(option,labelFor(item) + (item.name ? " · " + item.id : ""));
    target.append(option);
  }
  if (targets.some(item => String(item.id) === previousTarget)) target.value = previousTarget;

  target.disabled = !targets.length || Boolean(operation?.busy);
  q("send-review").querySelector("button").disabled ||= !targets.length;
  fill(q("listing-status"),listing ? ((listing.rooms || []).length + " · " + (listing.complete ? text("Complete listing","전체 목록") : text("Partial listing","부분 목록"))) : text("Connect to load your rooms.","로그인하면 채팅방 목록을 불러옵니다."));
  if (view === "rooms") {
    const query = q("room-search").value.trim().toLowerCase();
    renderRooms(q("room-list"),sorted.filter(item => !query || [item.name,item.id,item.type].some(value => String(value || "").toLowerCase().includes(query))),query ? text("No matching rooms.","검색 결과 없음") : text("No rooms loaded.","불러온 채팅방 없음"));
  }
}
const accountMessages = {
  "recovery-record-changed":["The record changed. Refresh, review the current restriction and authorize it again.","복구 기록이 바뀌었습니다. 새로고침해 현재 사유를 검토한 뒤 다시 승인하세요."],
  "original-device-identity-required":["Restore the original device identity and connection profile from the existing volume or a known backup. Sculk cannot recreate the registered identity.","기존 볼륨이나 확인된 백업에서 원래 기기 ID와 연결 설정을 복원하세요. 등록된 기기 ID는 재생성할 수 없습니다."],
  "registration-attempt-changed":["This approval belongs to an earlier attempt. Review the current status.","이 동의는 이전 시도에 해당합니다. 현재 상태를 확인하세요."],
  "provider-account-restricted":["The provider reports an account restriction. Resolve it through the official KakaoTalk app or support before trying again.","제공자가 계정 제한을 보고했습니다. 다시 시도하기 전에 공식 앱이나 고객센터에서 문제를 해결하세요."],
  "registration-consent-expired":["The panel’s 90-second consent window expired before Sculk requested a device code. Start a new attempt only when you are ready.","Sculk이 코드를 요청하기 전에 90초 패널 동의 시간이 끝났습니다. 준비가 되었을 때만 새로 인증하세요."],
  "registration-consent-declined":["Registration consent was declined. No device code was requested.","등록 동의를 거절했습니다. 기기 코드는 요청하지 않았습니다."],
  "registration-consent-cancelled":["The browser session or operator cancelled device registration consent.","브라우저 세션 만료 또는 운영자 요청으로 등록 동의가 취소됐습니다."],
  "registration-code-expired":["The provider did not issue an active device code. Review the device prompts and authentication status in the official app.","제공자가 유효한 기기 코드를 발급하지 않았습니다. 공식 앱에서 기기 및 인증 안내를 확인하세요."],
  "registration-confirmation-timeout":["Official-app confirmation did not arrive within the permitted window. Review the device prompts in the official app.","허용된 시간 안에 공식 앱의 등록 확인을 받지 못했습니다. 공식 앱의 기기 안내를 확인하세요."],
  "local-recovery-intervention-required":["The saved recovery record contains a provider restriction. Resolve it in the official app before approving another login.","저장된 복구 기록에 제공자 제한이 있습니다. 공식 앱에서 문제를 해결한 뒤 다시 인증을 승인하세요."],
  "an-account-operation-is-already-active":["An account operation is already active. Follow its status here.","이미 계정 작업이 진행 중입니다. 이 화면에서 상태를 확인하세요."],
  "preflight-in-progress":["Wait for the separate network preflight to finish before authenticating.","별도의 네트워크 사전 확인이 끝난 후 계정을 인증하세요."],
  "network-preflight-cooldown":["The local network preflight interval has not elapsed. This is separate from account authentication.","로컬 네트워크 사전 확인 간격이 지나지 않았습니다. 계정 인증과 별개입니다."],
  "another-management-change-is-in-progress":["A panel change is in progress. Wait for it to finish and review status.","관리 패널 작업이 진행 중입니다. 완료 후 상태를 확인하세요."],
  "profile-not-configured":["Save a validated connection profile before authenticating.","인증 전에 검증된 연결 설정을 저장하세요."],
  "profile-validation-required":["Open Advanced connection settings and correct the local profile errors.","고급 연결 설정을 열고 로컬 설정 오류를 수정하세요."],
  "private-profile-unavailable":["The saved private profile could not be read. Check its configuration and permissions.","저장된 비공개 프로필을 읽을 수 없습니다. 설정과 권한을 확인하세요."],
  "configured-account-mismatch":["Use the account bound to the saved profile.","저장된 프로필에 연결된 계정을 사용하세요."],
  "account-and-room-consent-required":["Approve the configured account and selected room before starting.","시작 전에 설정된 계정과 선택된 채팅방을 승인하세요."],
  "invalid-account-submission":["Check the saved account, selected room, and password field before submitting.","저장된 계정, 선택한 채팅방, 비밀번호 입력값을 확인하세요."],
  "session-owner-conflict":["Another process owns this account or device. Stop that operation before starting another.","다른 프로세스가 이 계정 또는 기기를 사용 중입니다. 기존 작업을 먼저 종료하세요."],
  "recovery-storage-unavailable":["The private recovery record could not be read or saved safely. Check host storage and permissions.","비공개 복구 기록을 안전하게 읽거나 저장할 수 없습니다. 호스트 저장소와 권한을 확인하세요."],
  "credentials-rejected":["The provider rejected the supplied credentials. Check the email and password in the official KakaoTalk app, then you can try again manually.","제공자가 자격 증명을 거부했습니다. 공식 카카오톡 앱에서 이메일과 비밀번호를 확인한 뒤 수동으로 다시 시도할 수 있습니다."],
  "server-rejected":["The remote service rejected a request. Review the stage and numeric code before taking further action.","원격 서비스가 요청을 거부했습니다. 다음 조치를 하기 전에 단계와 응답 코드를 확인하세요."],
  "session-rejected":["The remote service rejected LOCO authorization. Verify the account in the official app.","원격 서비스가 LOCO 인증을 거부했습니다. 공식 앱에서 계정을 확인하세요."],
  "session-revoked":["The remote session was revoked. Verify the account in the official app.","원격 세션이 취소되었습니다. 공식 앱에서 계정을 확인하세요."],
  "provider-rate-limited":["The authentication provider returned HTTP 429. Stop attempts and verify the account through the official app.","인증 제공자가 HTTP 429를 반환했습니다. 시도를 중단하고 공식 앱에서 계정을 확인하세요."],
  "provider-http-refused":["The authentication provider refused access. Check the HTTP code and verify the account in the official app.","인증 제공자가 접근을 거부했습니다. HTTP 코드와 공식 앱의 계정 상태를 확인하세요."],
  "http-status":["The authentication provider returned an HTTP error. Check the status code and provider availability.","인증 제공자가 HTTP 오류를 반환했습니다. 상태 코드와 서비스 가용성을 확인하세요."],
  "timeout":["The displayed stage timed out. Check the network route and review whether LOGINLIST was submitted.","표시된 단계에서 시간이 초과되었습니다. 네트워크 경로와 LOGINLIST 전송 여부를 확인하세요."],
  "session-timeout":["The LOCO session did not finish within its deadline. Check the transport and submission status.","LOCO 세션이 제한 시간 안에 완료되지 않았습니다. 전송 상태와 연결 경로를 확인하세요."],
  "session-connection-interrupted":["The LOCO connection ended. Check the transport and whether LOGINLIST was submitted.","LOCO 연결이 종료되었습니다. 연결 경로와 LOGINLIST 전송 여부를 확인하세요."],
  "http-transport-or-tls":["The provider connection or TLS verification failed. Check the host network and trust configuration.","제공자 연결 또는 TLS 검증에 실패했습니다. 호스트 네트워크와 신뢰 설정을 확인하세요."],
  "request-uncertain":["The panel did not receive the submission response. Refresh status before deciding what to do. The password was not resubmitted.","패널이 제출 응답을 받지 못했습니다. 상태를 새로고침한 뒤 다음 조치를 결정하세요. 비밀번호를 다시 전송하지 않았습니다."],
  "request-cancelled":["Account submission was cancelled.","계정 인증 제출을 취소했습니다."],
};
const accountCopy = (code, fallback) => accountMessages[code] ? text(...accountMessages[code]) : errors[code] ? describe(code) : fallback;
function dateText(seconds) {
  if (!Number.isFinite(seconds)) return null;
  const date = new Date(seconds*1000);
  return Number.isFinite(date.getTime())
    ? new Intl.DateTimeFormat(language.current,{dateStyle:"medium",timeStyle:"medium"}).format(date) : null;
}
function drawAccount() {
  const operation = authReport ? authReport.operation : status?.operation;
  const pending = operation?.pending ?? Boolean(operation && !["failed","disconnected","reauthorization-required"].includes(operation.phase));
  const recovery = authReport?.recovery;
  const preflight = authReport?.preflight;
  const request = authReport?.request;
  const roomFailed = operation?.phase === "room-verification-required";
  const failed = roomFailed || ["failed","reauthorization-required"].includes(operation?.phase);
  const deniedStart = request && request.outcome !== "accepted";
  const blocked = recovery?.state === "blocked";
  const confirmedProviderCode = ["https-authentication","post-registration-login","device-challenge","device-confirmation"]
    .includes(operation?.stage) && [27,-997].includes(operation?.server_status);
  const reason = confirmedProviderCode ? "provider-account-restricted"
    : operation?.stage === "device-challenge" && operation?.outcome === "credential-expired" ? "registration-code-expired"
    : operation?.stage === "device-confirmation" && ["timeout","credential-expired"].includes(operation?.outcome)
    ? "registration-confirmation-timeout" : operation?.http_status === 429 ? "provider-rate-limited" : [401,403].includes(operation?.http_status) ? "provider-http-refused" : operation?.outcome;
  const submission = operation?.loginlist_submission;
  const form = q("account");
  const revision = blocked && !originalIdentityMissing ? recovery?.review_revision : null;
  if (reviewRevision !== revision) {
    reviewRevision = revision;
    form.elements.recovery_approved.checked = false;
  }
  const reviewing = revision && form.elements.recovery_approved.checked;
  q("account-recovery-review").hidden = !revision || Boolean(pending);
  const locked = Boolean(authSubmitting || awaitedAttempt || awaitingReview || pending);
  form.querySelector('button[type="submit"]').disabled = Boolean(locked || originalIdentityMissing ||
    (blocked && !reviewing) || preflight?.state === "in-progress");
  form.elements.email.disabled = locked;
  form.elements.password.disabled = locked;
  form.elements.account_approved.disabled = locked;
  form.elements.recovery_approved.disabled = locked;
  q("show-password").disabled = locked;
  q("cancel").disabled = !pending || !operation?.owner;
  const disabledReason = originalIdentityMissing ? accountCopy("original-device-identity-required")
    : blocked && !reviewing ? accountCopy("local-recovery-intervention-required")
    : preflight?.state === "in-progress" ? accountCopy("preflight-in-progress") : "";
  q("login-disabled-reason").hidden = !disabledReason;
  fill(q("login-disabled-reason"),disabledReason);
  q("account-status-rooms").hidden = !(operation?.owner && ["ready","awaiting-room-selection","room-verification-required","running"].includes(operation.phase));
  q("account-status").dataset.state = blocked ? "blocked" : failed || deniedStart || authNotice ? "failed" : pending ? "pending" : "idle";
  const header = authSubmitting ? text("Submitting the authorized request…","승인된 요청을 제출하는 중…")
    : originalIdentityMissing ? accountCopy("original-device-identity-required")
    : authNotice ? accountCopy(authNotice, text("The panel could not start authentication. Review the request and saved profile.","인증을 시작할 수 없습니다. 요청과 저장된 프로필을 확인하세요."))
    : roomFailed ? text("The account is connected. The saved room could not be verified. Refresh rooms to check it again or disconnect to reset the saved room.","계정은 연결됐지만 저장된 채팅방을 확인하지 못했습니다. 채팅방을 새로고침해 다시 확인하거나, 연결을 해제한 뒤 저장된 채팅방을 초기화하세요.")
    : pending ? (phases[operation.phase] ? text(...phases[operation.phase]) : operation.phase)
    : failed ? accountCopy(reason, text("Authentication stopped. Review the recorded stage and failure category.","인증이 중단됐습니다. 기록된 단계와 오류 범주를 확인하세요."))
    : blocked ? accountCopy("local-recovery-intervention-required")
    : deniedStart && request.outcome !== "preflight-in-progress" ? accountCopy(request.outcome, text("The panel declined the last submission.","패널이 마지막 요청을 거부했습니다."))
    : awaitedAttempt ? text("Accepted. Waiting for the account worker…","요청을 받았습니다. 계정 작업을 기다리는 중…")
    : text("Waiting for an authorized account request.","승인된 계정 인증 요청을 기다리는 중입니다.");
  if (q("account-status-message").textContent !== header) fill(q("account-status-message"),header);
  q("account-status-stale").hidden = !authStale;
  fill(q("account-status-stale"),text("Status refresh failed. The details below are from the last successful check. Use Refresh to check again.","상태 새로고침에 실패했습니다. 아래는 마지막으로 확인된 상태입니다. 새로고침으로 다시 확인하세요."));
  const details = q("account-status-details");
  details.replaceChildren();
  const add = (en,ko,value) => { if (value !== null && value !== undefined) row(details,text(en,ko),value); };
  add("Last panel request","마지막 패널 요청",request?.outcome);
  add("Request time","요청 시각",dateText(request?.recorded_at));
  add("Current stage","현재 단계",operation?.stage);
  add("Attempt started","시도 시작",dateText(operation?.started_at));
  add("Last state change","마지막 상태 변경",dateText(operation?.updated_at));
  add("Attempt ended","시도 종료",dateText(operation?.finished_at));
  add("LOGINLIST write","LOGINLIST 전송",{
    "not-submitted":text("Not submitted","전송하지 않음"),
    "write-unconfirmed":text("Write started, completion unknown","전송 시작, 완료 여부 불명"),
    written:text("Written to transport","전송 계층에 기록됨")
  }[submission]);
  add("Failure category","실패 범주",failed ? operation.outcome : null);
  add("Authentication result","인증 결과",failed && blocked ? accountCopy(reason, null) : null);
  add("Current operation provider code","현재 작업의 제공자 코드",
    operation?.http_status != null ? "HTTP " + operation.http_status : operation?.server_status ?? (failed ? text("Unknown","알 수 없음") : null));
  add("Current operation failure source","현재 작업의 실패 출처",failed
    ? (operation?.server_status != null || operation?.http_status != null ? text("Provider response","제공자 응답")
      : operation?.outcome?.startsWith("registration-consent-") ? text("Local panel consent","로컬 패널 동의") : text("Unknown","알 수 없음")) : null);
  add("Local admission","로컬 인증 승인",blocked
    ? text("Owner review of provider restriction required","제공자 제한에 대한 소유자 확인 필요")
    : recovery?.intervention ? text("Previous record does not block manual login","이전 기록은 수동 로그인을 차단하지 않음") : null);
  const last = recovery?.last_failure;
  if (last?.origin) {
    add("Last recorded failure stage","최근 실패 기록 단계",last.origin.stage);
    add("Last recorded failure time","최근 실패 기록 시각",dateText(last.origin.recorded_at));
    add("Last recorded response code","최근 기록된 응답 코드",
      last.origin.http_status != null ? "HTTP " + last.origin.http_status : last.origin.server_status);
  }
  add("Last manual recovery admission","최근 수동 복구 승인 시각",dateText(recovery?.last_review_admitted_at));
  const resolved = recovery?.verified_reviews?.at(-1);
  if (resolved) {
    add("Last resolved restriction","최근 해결한 제한",resolved.intervention);
    add("Verified after review","복구 후 인증 시각",dateText(resolved.verified_at));
  }
  add("Network preflight","네트워크 사전 확인",preflight?.state);
  add("Preflight last started","사전 확인 시작 시각",dateText(preflight?.started_at));
  add("Preflight completed","사전 확인 종료 시각",dateText(preflight?.finished_at));
  add("Preflight cooldown","사전 확인 대기 시간",preflight?.cooldown_seconds ? preflight.cooldown_seconds + " s" : null);
  add("Recovery record","복구 기록",recovery?.state);
  add("First recorded restriction","최초 기록된 제한",recovery?.intervention);
  if (recovery?.intervention) {
    const unknown = text("Unavailable in this record","이 기록에는 없음");
    add("Restriction origin","제한이 기록된 단계",recovery.origin?.stage || unknown);
    add("Restriction recorded at","제한 기록 시각",dateText(recovery.origin?.recorded_at) || unknown);
    add("Exhausted budget","소진된 한도",recovery.origin?.budget);
    const recordedCode = recovery.origin?.server_status;
    add("Historical provider code","과거 제공자 코드",recovery.origin?.http_status != null ? "HTTP " + recovery.origin.http_status : recordedCode ?? unknown);
    if (recordedCode === 12 && ["https-authentication","post-registration-login","explicit-refresh"].includes(recovery.origin?.stage)) {
      add("Recorded provider reason","과거 제공자 사유",text("Credentials rejected · password mismatch response","자격 증명 거부 · 비밀번호 불일치 응답"));
    } else if (["https-authentication","post-registration-login"].includes(recovery.origin?.stage) && [27,-997].includes(recordedCode)) {
      add("Recorded provider reason","과거 제공자 사유",text("Account restriction response","계정 제한 응답"));
    }
    if (blocked) add("Required action","필요한 조치",recovery.official_account_verification_required
      ? text("Verify the account in the official app, then have the operator review the saved restriction.","공식 앱에서 계정 상태를 확인한 뒤 운영자가 저장된 제한을 검토해야 합니다.")
      : text("Operator review is required. Inspect the recorded stage and resolve the cause before another approval.","운영자 검토가 필요합니다. 기록된 단계와 원인을 확인한 뒤에만 다시 승인하세요."));
  } else if (recovery?.state === "unavailable") {
    add("Required action","필요한 조치",accountCopy("recovery-storage-unavailable"));
  }
  for (const [key,en,ko] of [["passwords","Password admissions","비밀번호 제출 승인"],["connections","LOCO connection admissions","LOCO 연결 승인"]]) {
    const attempts = recovery?.[key];
    if (!attempts) continue;
    add(en,ko,attempts.within_window + text(" recently recorded","건 최근 기록"));
    if (attempts.recorded_at.length) add(en + " recorded at",ko + " 기록 시각",attempts.recorded_at.map(dateText).join(" · "));
  }
}
async function refreshAccount() {
  const revision = ++accountRefresh;
  try {
    const latest = await api("/api/account/status");
    if (revision !== accountRefresh || !csrf) return;
    authReport = latest;
    authStale = false;
    awaitingReview = false;
    if (latest.operation?.attempt_id === awaitedAttempt) awaitedAttempt = null;
  } catch (error) {
    if (revision === accountRefresh && csrf) authStale = true;
  }
  drawAccount();
}
async function poll() {
  if (!csrf || polling) return;
  clearTimeout(timer);
  polling = true;
  try {
    status = await api("/api/status");
    const operation = status.operation;
    if (view === "authentication" || (view === "overview" && (!authReport || authReport.operation?.updated_at !== operation?.updated_at)) || awaitedAttempt || awaitingReview) await refreshAccount();
    if (!document.hidden && (view === "overview" || view === "diagnostics")) await loadActivity();
    if (!document.hidden && view === "diagnostics" && q("protocol-panel").open) await loadTrace();
    if (operation?.owner && (["rooms","overview","configuration"].includes(view) || operation.challenge_available)) {
      try { accountView = await api("/api/private"); }
      catch { if (operation.challenge_available && view === "authentication") authStale = true; accountView = null; }
    } else if (!operation?.challenge_available) {
      if (accountView) accountView.challenge = null;
      if (!operation?.owner || operation.phase === "disconnected" || operation.phase === "failed") accountView = null;
    }
    if (operation?.phase === "ready" && accountView?.selected?.id && profile?.test_room_id !== accountView.selected.id) {
      await loadProfile();
    }
    if (!selectionInitialized && operation?.owner && accountView?.rooms) {
      chosenRooms = new Set(savedRooms);
      selectionInitialized = true;
    }
    if (operation?.running && accountView?.runtime_rooms && !roomUpdating) {
      chosenRooms = new Set(accountView.runtime_rooms.filter(item => item.enabled).map(item => String(item.id)));
    }
    if (operation?.phase === "ready" && accountView?.rooms && !roomUpdating) {
      const available = new Set((accountView.rooms.rooms || []).map(item => String(item.id)));
      if (accountView.selected?.id) available.add(String(accountView.selected.id));
      // Keep configured IDs visible even if a partial listing does not include them.
      // The server still rejects rooms outside the verified account listing.
      if (accountView.rooms.complete) chosenRooms = new Set([...chosenRooms].filter(id => available.has(id)));
    }
    draw();
  } catch (error) {
    if (view === "authentication") { authStale = true; drawAccount(); }
    else notify(error.message);
  } finally {
    polling = false;
    if (csrf) {
      const checking = view === "authentication" && authReport?.operation?.pending
        && ["authenticating","connecting","requesting-device-code"].includes(authReport.operation.phase);
      timer = setTimeout(() => poll().catch(error => notify(error.message)),document.hidden ? 10000 : checking ? 750 : 3000);
    }
  }
}
async function loadProfile() {
  const response = await api("/api/profile");
  profile = response.profile;
  originalIdentityMissing = Boolean(response.original_identity_missing);
  savedRooms = (response.room_ids || []).map(String);
  q("room-ids").value = savedRooms.join("\n");
  fill(q("device-status"),text("Registered local identity","등록된 로컬 기기") + " · " +
    (response.device_identity_present ? text("Present","있음") : text("Unavailable","없음")) +
    " · " + (profile?.profile_validated ? text("Owner attestation recorded","소유자 검증 기록 있음"):text("Owner attestation pending","소유자 검증 대기")));
  const settings = q("settings").elements;
  const defaults = {protocol_profile:"android-tablet",app_version:"25.9.2",os_version:"13",api_level:"33",device_name:"SM-T870",connection_mode:"direct",follow_assigned_endpoints:true,allowed_endpoints:[{host:"booking-loco.kakao.com",port:443}]};
  const values = profile || defaults;
  for (const name of ["protocol_profile","test_room_id","app_version","os_version","api_level","device_name","connection_mode","tcp_proxy_host","tcp_proxy_port","server_key_sha256"]) {
    settings[name].value = values[name] ?? "";
  }
  settings.follow_assigned_endpoints.checked = Boolean(values.follow_assigned_endpoints);
  settings.allowed_endpoints.value = (values.allowed_endpoints || []).map(endpoint => `${endpoint.host}:${endpoint.port}`).join("\n");
  if (profile) q("account").elements.email.value = profile.email || "";
  q("account").elements.email.readOnly = Boolean(response.device_identity_present || profile?.expected_user_id);
  fill(q("verified-account-id"),profile?.expected_user_id);
  fill(q("account-room-note"),savedRooms.length ? text("Saved operating rooms: ","저장된 운영 채팅방: ") + savedRooms.length : text("Choose rooms after login.","로그인 후 채팅방을 선택합니다."));
  fill(q("connection-note"),profile ? text("Connection settings saved.","연결 설정이 저장되어 있습니다.") : text("Default Android Tablet connection. First login asks for approval of the pinned reference key.","Android Tablet 기본 연결. 최초 로그인 시 공개 소스의 고정 키 사용 동의를 받습니다."));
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
function renderFileList() {
  const list = q("script-list");
  const signature = JSON.stringify([scriptFiles,editor.name,language.current]);
  if (list.dataset.signature === signature) return;
  list.dataset.signature = signature;
  list.replaceChildren(...scriptFiles.map(name => {
    const button = document.createElement("button");
    button.type = "button"; button.className = "file";
    button.dataset.filename = name;
    if (name === editor.name) button.setAttribute("aria-current","true");
    fill(button,"◇ " + name);
    button.addEventListener("click",run(() => openScript(name)));
    return button;
  }));
}
async function listScripts() {
  const {scripts} = await api("/api/scripts");
  scriptFiles = scripts;
  renderFileList();
  fill(q("available-scripts"),text("Available files: ","저장된 파일: ") + (scripts.join(", ") || text("None","없음")));
  if (view === "scripts" && !editor.name && !editor.dirty && !q("script-name").value && scripts.length) await openScript(scripts[0]);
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
  renderFileList();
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
  if (editor.dirty && !ask("Validate saved files? Your editor has unsaved changes.","저장된 파일을 검증할까요? 편집기에 저장하지 않은 변경이 있습니다.")) return;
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

function drawEntries(container, entries) {
  const fragment = document.createDocumentFragment();
  const formatter = new Intl.DateTimeFormat(language.current,{timeStyle:"medium",hourCycle:"h23"});
  for (const entry of entries) {
    const line = document.createElement("div"), time = document.createElement("time");
    const level = document.createElement("span"), content = document.createElement("span");
    time.textContent = Number.isFinite(entry.time) ? formatter.format(new Date(entry.time*1000)) : "—";
    level.className = "level " + ({info:"good",warn:"warn",error:"bad"}[entry.level] || "muted");
    fill(level,entry.level.toUpperCase());
    fill(content,entry.message ?? `${entry.event} · ${entry.outcome}`);
    line.className = "entry"; line.append(time,level,content); fragment.append(line);
  }
  if (!entries.length) {
    const empty = document.createElement("span");
    empty.className = "muted";
    fill(empty,text("No matching activity.","표시할 활동이 없습니다."));
    fragment.append(empty);
  }
  container.replaceChildren(fragment);
}
function renderActivity() {
  const recent = journal.slice(-8);
  drawEntries(q("recent-activity"),recent);
  fill(q("recent-count"),text("Recent events","최근 이벤트") + " · " + recent.length);
  const selected = q("activity-level").value, query = q("activity-search").value.trim().toLocaleLowerCase();
  const entries = journal.filter(entry => entry.id > consoleClear).concat(consoleOutput)
    .sort((a,b) => a.time - b.time)
    .filter(entry => (!selected || entry.level === selected) &&
      (!query || [entry.level,entry.event,entry.outcome,entry.message].filter(Boolean).join(" ").toLocaleLowerCase().includes(query)));
  const log = q("console-activity"), position = log.scrollTop;
  drawEntries(log,entries);
  fill(q("console-entry-count"),entries.length + text(" entries","개 항목"));
  log.scrollTop = q("auto-scroll").checked ? log.scrollHeight : position;
}
async function loadActivity() {
  const revision = activityRevision;
  const {entries} = await api("/api/activity?after=" + journalCursor);
  if (activityRevision !== revision || !csrf) return;
  const fresh = entries.filter(entry => entry.id > journalCursor);
  if (!fresh.length) return;
  journalCursor = fresh.at(-1).id;
  journal = journal.concat(fresh).slice(-128);
  renderActivity();
}
function suggestedCommands() {
  const input = q("console-input").value.trimStart().replace(/\s+/g," ");
  return input ? commandCatalog.filter(command => command.startsWith(input) && command !== input).slice(0,5) : [];
}
function showSuggestions() {
  const list = q("command-suggestions"), suggestions = suggestedCommands();
  list.hidden = !suggestions.length;
  list.replaceChildren(...suggestions.map(command => {
    const li = document.createElement("li"), button = document.createElement("button");
    button.type = "button"; fill(button,command);
    button.addEventListener("click",() => {
      q("console-input").value = command; q("console-input").focus(); showSuggestions();
    });
    li.append(button);
    return li;
  }));
}
q("console-input").addEventListener("input",showSuggestions);
q("console-input").addEventListener("keydown",event => {
  const input = event.currentTarget;
  if (event.key === "ArrowUp" || event.key === "ArrowDown") {
    event.preventDefault();
    commandIndex = Math.min(commandHistory.length,Math.max(0,commandIndex + (event.key === "ArrowUp" ? -1 : 1)));
    input.value = commandHistory[commandIndex] || "";
  } else if (event.key === "Tab" && !event.shiftKey) {
    const [completion] = suggestedCommands();
    if (!completion) return;
    event.preventDefault(); input.value = completion;
  } else if (event.key === "Escape") {
    q("command-suggestions").hidden = true; return;
  } else {
    return;
  }
  showSuggestions();
});
q("activity-search").addEventListener("input",renderActivity);
q("activity-level").addEventListener("change",renderActivity);
q("auto-scroll").addEventListener("change",renderActivity);
on("clear-activity",() => { consoleClear = journalCursor; consoleOutput = []; renderActivity(); });
on("console-form",async event => {
  if (commandBusy) return;
  const input = q("console-input"), line = input.value.trim();
  input.value = ""; showSuggestions();
  if (!line) return;
  if (!/^sculk(?:\s|$)/u.test(line)) throw new Error(text("Begin each command with sculk.","모든 명령은 sculk로 시작합니다."));
  commandBusy = true;
  const runButton = event.target.querySelector("button"), revision = activityRevision;
  runButton.disabled = true;
  try {
    const answer = await api("/api/console/execute",{line},false,70000);
    if (!csrf || revision !== activityRevision) return;
    const canonical = answer.output?.history ? "sculk " + answer.output.history : null;
    if (canonical && commandHistory.at(-1) !== canonical) commandHistory = commandHistory.concat(canonical).slice(-32);
    commandIndex = commandHistory.length;
    const output = answer.ok ? answer.output.text : answer.error;
    const bound = 24_000;
    const excerpt = output?.length > bound ? output.slice(0,bound) + "\n" + text("Output truncated.","출력이 잘렸습니다.") : output;
    const message = [canonical,excerpt?.trim() || text("Command completed.","명령이 완료됐습니다.")].filter(Boolean).join("\n");
    consoleOutput = consoleOutput.concat({time:Date.now()/1000,level:answer.ok ? "info" : "error",message}).slice(-16);
    renderActivity();
    if (canonical?.startsWith("sculk update ")) await loadRelease();
    await poll();
  } finally {
    commandBusy = false; runButton.disabled = false;
  }
},"submit");

all("[data-language]").forEach(button => button.addEventListener("click",() => setLanguage(text("ko","en"))));
all("[data-page-link]").forEach(button => button.addEventListener("click",run(() => selectView(button.dataset.pageLink))));
q("theme-toggle").addEventListener("click",() => setTheme(theme === "dark" ? "light" : "dark"));
q("theme-select").addEventListener("change",event => setTheme(event.target.value));
q("language-select").addEventListener("change",event => setLanguage(event.target.value));
q("show-password").addEventListener("click",() => syncPasswordVisibility(q("account").elements.password.type === "password"));
function setLanguage(value) {
  language.current = value; preference("sculk-language",value); updateLanguage();
}
function setTheme(value) {
  theme = value; preference("sculk-theme",value); applyTheme();
}
function applyTheme() {
  document.body.classList.toggle("light",theme === "light");
  q("theme-select").value = theme;
  fill(q("theme-toggle"),theme === "light" ? text("Dark","어둡게") : text("Light","밝게"));
}
function syncPasswordVisibility(show = q("account").elements.password.type === "text") {
  const button = q("show-password");
  q("account").elements.password.type = show ? "text" : "password";
  button.setAttribute("aria-pressed",String(show));
  const label = show ? text("Hide","숨기기") : text("Show","표시");
  fill(button,label); button.setAttribute("aria-label",label + text(" password"," 비밀번호"));
}
window.addEventListener("beforeunload",event => { if (editor.dirty) {event.preventDefault(); event.returnValue = "";} });
q("script-name").addEventListener("input",()=>{editor.dirty=true;redrawEditor();});
q("protocol-panel").addEventListener("toggle",run(() => q("protocol-panel").open ? loadTrace() : undefined));
all("[data-view]").forEach(button => button.addEventListener("click",run(() => selectView(button.dataset.view))));
on("login",async () => {
  const form = q("login"), password = form.elements.password.value, setup = setupRequired ? form.elements.setup.value : null;
  form.reset();
  await api("/api/login",{password,setup},true);
  await enter();
},"submit");
on("password-recovery",() => {
  setupRequired = true;
  q("password-recovery").hidden = true;
  q("setup-row").hidden = false;
  q("login").elements.setup.required = true;
  q("login").elements.password.autocomplete = "new-password";
  q("login").reset();
  q("login").elements.setup.focus();
  updateLanguage();
});
on("change-password",async () => {
  const form = q("change-password");
  const body = {current:form.elements.current.value,password:form.elements.password.value};
  form.reset();
  await api("/api/password/change",body);
  await showGate();
},"submit");
on("logout",async () => {
  if (editor.dirty && !ask("Log out and discard unsaved edits?","저장하지 않은 변경을 버리고 로그아웃할까요?")) return;
  await api("/api/logout",{confirm:true}); await showGate();
});
on("account",async () => {
  const button = q("account").querySelector('button[type="submit"]');
  if (authSubmitting || button.disabled) return;
  const form = q("account"), e = form.elements;
  const fields = {email:e.email.value.trim(),password:e.password.value,account_approved:e.account_approved.checked};
  if (e.recovery_approved.checked && reviewRevision) fields.recovery_review = reviewRevision;
  if (!fields.account_approved || !fields.password) return;
  authSubmitting = true;
  authNotice = null;
  e.password.value = "";
  syncPasswordVisibility(false);
  let submitted = false;
  drawAccount();
  try {
    if (!profile) {
      if (q("advanced-connection").open) {
        if (!q("settings").reportValidity() || !await saveConnection()) {
          authNotice = "profile-validation-required";
          return;
        }
      } else {
        if (!ask("Use the Android Tablet reference preset? It pins the RSA key published by Agent Messenger/OpenKakao. Current Kakao server compatibility and key provenance are not independently verified. Use advanced settings for your own trusted key.","Android Tablet 기본 설정을 사용할까요? Agent Messenger/OpenKakao에 공개된 RSA 키를 고정 사용합니다. 현재 호환성과 키 출처는 독립 검증되지 않았습니다. 직접 확인한 키는 고급 설정에서 지정하세요.")) {
          authNotice = "request-cancelled";
          return;
        }
        const result = await api("/api/profile/reference",{email:fields.email,confirm:true});
        if (!result.ok) {
          q("advanced-connection").open = true;
          configResult(result);
          authNotice = "profile-validation-required";
          return;
        }
        await loadProfile();
      }
    } else if (profile.email !== fields.email) {
      q("advanced-connection").open = true;
      if (!q("settings").reportValidity() || !await saveConnection()) {
        authNotice = "configured-account-mismatch";
        return;
      }
    }
    fields.room = profile?.test_room_id || "";
    fields.room_approved = Boolean(fields.room);
    dropReview();
    accountView = null;
    chosenRooms = new Set(savedRooms);
    selectionInitialized = true;
    submitted = true;
    const reply = await api("/api/account/start",fields);
    awaitedAttempt = reply.attempt_id;
  } catch (error) {
    authNotice = submitted && error.code === "request-uncertain" ? "request-uncertain" : error.code || "profile-validation-required";
    awaitingReview = authNotice === "request-uncertain";
  } finally {
    fields.password = "";
    e.account_approved.checked = false;
    e.recovery_approved.checked = false;
    authSubmitting = false;
    drawAccount();
    await refreshAccount();
  }
},"submit");
on("account-status-refresh",async () => { await refreshAccount(); if (originalIdentityMissing) await loadProfile(); });
q("account").elements.recovery_approved.addEventListener("change",drawAccount);
on("account-status-rooms",() => selectView("rooms"));
for (const [id,path] of [
  ["receive","/api/test/receive"],
  ["members","/api/rooms/members"],["list-rooms","/api/rooms/list"],["attest","/api/profile/attest"],
  ["preflight","/api/preflight"],
]) {
  on(id,async () => {
    if (id === "attest" && !ask("Record your owner attestation for this exact profile and room?","이 프로필과 채팅방을 소유자가 검증한 것으로 기록할까요?")) return;
    try { await api(path,{confirm:true}); }
    catch (error) {
      if (id !== "preflight") throw error;
      authNotice = error.code; await refreshAccount(); return;
    }
    if (id === "preflight") { authNotice = null; await refreshAccount(); }
    if (id === "attest") await loadProfile();
    await poll();
  });
}
on("cancel",async () => {
  if (!ask("Disconnect the KakaoTalk account and stop its bot?","카카오톡 인증을 해제하고 봇을 중지할까요?")) return;
  await api("/api/account/cancel",{confirm:true}); await poll();
});
async function registerDecision(confirm) {
  const id = status?.operation?.attempt_id;
  if (!id || !status.operation.registration) return;
  q("registration-actions").hidden = true;
  try { await api("/api/account/register",{confirm,attempt_id:id}); }
  catch (error) { authNotice = error.code; }
  await poll();
}
on("register-yes",() => registerDecision(true));
on("register-no",() => registerDecision(false));
on("resolve-write",async () => {
  if (ask("Confirm that you reconciled the uncertain attempt outside Sculk. No message will be sent.","결과가 불명확한 전송을 외부에서 확인했습니까? 메시지를 다시 보내지 않습니다.")) {
    await api("/api/test/resolve",{confirm:true}); await poll();
  }
});
on("send-review",async () => {
  const field = q("send-review").elements.text, message = field.value;
  const room = q("send-review").elements.room.value;
  dropReview();
  review = await api("/api/test/review",{text:message,room});
  fill(q("review-room"),review.room); fill(q("review-text"),review.text); q("review").hidden = false;
},"submit");
on("dismiss-review",async () => dropReview());
on("submit-write",async () => {
  if (!review) return;
  const ticket = review.ticket; await api("/api/test/send",{ticket}); dropReview(); q("send-review").elements.text.value = ""; await poll();
});
on("activate",async () => {
  const writes = q("activate").elements.writes.checked;
  const rooms = [...chosenRooms];
  if (!rooms.length) throw new Error(describe("invalid-room-scope"));
  const names = new Map((accountView?.rooms?.rooms || []).map(item => [String(item.id), item.name]));
  if (accountView?.selected?.name) names.set(String(accountView.selected.id),accountView.selected.name);
  const labels = rooms.map(id => names.get(id) ? names.get(id) + " (" + id + ")" : id);
  if (!ask("Start the bot in these rooms" + (writes ? " and allow replies?" : " in read-only mode?") + "\n" + labels.join("\n"),"다음 채팅방에서 봇을 시작할까요?\n" + labels.join("\n") + "\n" + (writes ? "답장 허용" : "읽기 전용"))) return;
  const validation = await api("/api/scripts/validate",{confirm:true});
  if (!validation.ok) {
    await selectView("scripts");
    await validateScripts();
    return;
  }
  if (writes && !status.write_policy) await api("/api/runtime/policy",{writes:true,prefixes:null,confirm:true});
  await api("/api/runtime/start",{writes,confirm:true,trigger:null,rooms});
  await poll();
},"submit");
on("stop-runtime",async () => { await api("/api/runtime/stop",{confirm:true}); await poll(); });
on("bot-scripts",async () => selectView("scripts"));
on("bot-reload",async () => { await api("/api/scripts/reload",{confirm:true}); await poll(); });
on("reset-room",async () => {
  if (!ask("Clear the saved room and its attestation? Choose a new room after the next login.","저장된 채팅방과 해당 방의 검증 기록을 초기화할까요? 다음 로그인 후 새 방을 선택할 수 있습니다.")) return;
  await api("/api/profile/room/reset",{confirm:true}); await loadProfile(); await poll();
});
on("open-connection",async () => { await selectView("authentication"); q("advanced-connection").open = true; });
async function saveConnection() {
  const e = q("settings").elements, settings = {};
  const email = q("account").elements.email;
  if (!email.reportValidity()) return false;
  settings.email = email.value.trim();
  settings.expected_user_id = profile?.expected_user_id || "";
  for (const name of ["protocol_profile","test_room_id","app_version","os_version","api_level","device_name","connection_mode","server_key_sha256"]) {
    settings[name] = e[name].value.trim();
  }
  settings.follow_assigned_endpoints = settings.protocol_profile === "android-tablet" && settings.connection_mode === "direct" && e.follow_assigned_endpoints.checked;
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
  if (result.ok) {
    e.key.value = ""; e.trust_approved.checked = false;
    await loadProfile();
    q("advanced-connection").open = false;
  }
  return Boolean(result.ok);
}
on("settings",saveConnection,"submit");
q("room-search").addEventListener("input",draw);
on("manage-rooms",async () => selectView("rooms"));
on("room-preferences",async () => {
  const rooms = [...new Set(q("room-ids").value.split(/[\s,]+/).filter(Boolean))];
  if (rooms.length > 16 || rooms.some(id => !/^[1-9][0-9]{0,18}$/.test(id))) throw new Error(describe("invalid-room-scope"));
  await api("/api/rooms/preferences",{rooms});
  savedRooms = rooms; chosenRooms = new Set(rooms);
  q("room-ids").value = rooms.join("\n");
  selectionInitialized = true;
  notify(text("Operating rooms saved.","운영 채팅방 저장 완료"));
  draw();
},"submit");
function drawKickPermissions(listed,operation) {
  const form = q("kick-permission"), select = form.elements.room, selected = select.value;
  const rooms = new Map([...listed].filter(([,room]) => !room.unverified));
  select.replaceChildren();
  const placeholder = document.createElement("option"); placeholder.value = "";
  fill(placeholder,text("Choose a room","채팅방 선택")); select.append(placeholder);
  for (const room of [...rooms.values()].sort((a,b) => (a.name || a.id).localeCompare(b.name || b.id,language.current))) {
    const option = document.createElement("option"); option.value = String(room.id);
    fill(option,room.name || text("Room ","채팅방 ") + room.id); select.append(option);
  }
  if ([...select.options].some(option => option.value === selected)) select.value = selected;
  const locked = kickSaving || !kickPolicy || Boolean(operation?.running || operation?.busy);
  const connected = operation?.owner && ["ready","awaiting-room-selection"].includes(operation.phase);
  const roomId = select.value;
  const snapshot = accountView?.member_list?.room === roomId && !kickLoading ? accountView.member_list : null;
  const members = snapshot?.members || [], memberNames = new Map(members.map(member => [member.id,member.name]));
  const query = form.elements.query.value.trim().toLocaleLowerCase();
  const previous = form.elements.sender.value;
  const options = form.elements.sender;
  const frequency = new Map();
  for (const member of members) frequency.set(member.name,(frequency.get(member.name)||0)+1);
  const memberLabel = member => member.name
    ? member.name + (frequency.get(member.name)>1 ? " · " + member.id : "")
    : text("Unnamed member ","이름 없는 멤버 ") + member.id;
  options.replaceChildren();
  const none = document.createElement("option"); none.value = "";
  fill(none,text("Choose a member","멤버 선택")); options.append(none);
  for (const member of [...members].filter(member => !query || (member.name || "").toLocaleLowerCase().includes(query)).sort((a,b)=>memberLabel(a).localeCompare(memberLabel(b),language.current))) {
    const option = document.createElement("option"); option.value=member.id; fill(option,memberLabel(member)); options.append(option);
  }
  if ([...options.options].some(option=>option.value===previous)) options.value=previous;
  select.disabled = locked || !connected;
  form.elements.query.disabled = locked || !members.length;
  options.disabled = locked || !members.length;
  q("refresh-kick-members").disabled = locked || !connected || !roomId || kickLoading;
  form.querySelector('button[type="submit"]').disabled = locked || !connected || !options.value;
  fill(q("kick-member-status"), !roomId ? text("Select a room to load its members.","채팅방을 선택하면 멤버 목록을 불러옵니다.")
    : kickLoading || (kickRequestedRoom===roomId && !snapshot && operation?.busy) ? text("Loading members…","멤버 불러오는 중…")
    : kickMemberError || snapshot?.error ? text("Could not load members. Refresh to retry.","멤버 조회에 실패했습니다. 새로고침으로 다시 시도하세요.")
    : snapshot ? (snapshot.complete ? "" : text("Partial list · ","부분 목록 · ")) + members.length + text(" members","명")
    : text("Refresh to load members.","새로고침을 눌러 멤버를 불러오세요."));
  fill(q("kick-note"),locked && !kickSaving
    ? text("Stop the bot before changing permissions.","권한 변경 전 봇을 중지하세요. 계정 인증은 유지됩니다.")
    : kickPolicy?.default
      ? text("Warning: existing configuration grants permission by default.","주의: 기존 설정에 모든 사용자 기본 허용이 설정되어 있습니다.")
      : text("Only explicitly granted members can kick.","지정한 관리자만 강퇴할 수 있습니다."));
  const list = q("kick-rules"); list.replaceChildren();
  for (const rule of kickPolicy?.rules || []) {
    const entry = document.createElement("div"), info = document.createElement("div"), title = document.createElement("strong"), meta = document.createElement("div"), button = document.createElement("button");
    entry.className = "room-row"; info.className = "room-info"; meta.className = "muted";
    const name = rule.room === roomId ? memberNames.get(rule.sender) : null;
    fill(title,name || text("Member ","멤버 ") + rule.sender);
    fill(meta,(rooms.get(rule.room)?.name || rule.room) + " · " + (rule.grant ? text("Granted","허용") : text("Denied","차단")));
    button.type = "button"; button.disabled = locked;
    fill(button,rule.grant ? text("Revoke","권한 해제") : text("Grant","권한 부여"));
    button.addEventListener("click",run(async () => changeKickPermission(rule.room,rule.sender,!rule.grant,name || rule.sender)));
    info.append(title,meta); entry.append(info,button); list.append(entry);
  }
  if (!list.children.length) {
    const p = document.createElement("p"); p.className = "muted room-empty";
    fill(p,text("No explicit permissions.","등록된 강퇴 권한이 없습니다.")); list.append(p);
  }
}
async function changeKickPermission(room,sender,grant,displayName) {
  if (kickSaving) return;
  const roomName = accountView?.rooms?.rooms?.find(item=>String(item.id)===room)?.name || room;
  if (!ask((grant?"Grant":"Revoke") + " kick permission for " + displayName + " in " + roomName + "?",roomName + " 채팅방에서 " + displayName + "의 강퇴 권한을 " + (grant?"부여":"해제") + "할까요?")) return;
  kickSaving = true; draw();
  try {
    kickPolicy = await api("/api/permissions/kick",{room,sender,grant,confirm:true});
    notify(text("Permission saved.","강퇴 권한 저장 완료"));
  } finally { kickSaving = false; draw(); }
}
async function loadKickMembers() {
  const e=q("kick-permission").elements, room=e.room.value;
  if (!room || kickLoading) return;
  kickLoading=true; kickRequestedRoom=room; kickMemberError=null;
  e.sender.value=""; e.query.value="";
  if (accountView) accountView.member_list=null;
  draw();
  try {
    await api("/api/rooms/member-list",{room,confirm:true});
    await poll();
  } catch (error) {
    kickMemberError=error.message;
    throw error;
  } finally { kickLoading=false; draw(); }
}
q("kick-permission").elements.room.addEventListener("change",run(async () => {
  kickRequestedRoom=null; kickMemberError=null;
  q("kick-permission").elements.query.value="";
  q("kick-permission").elements.sender.value="";
  if (q("kick-permission").elements.room.value) await loadKickMembers();
  else draw();
}));
q("kick-permission").elements.query.addEventListener("input",draw);
q("kick-permission").elements.sender.addEventListener("change",draw);
on("refresh-kick-members",loadKickMembers);
on("kick-permission",async () => {
  const e=q("kick-permission").elements;
  const member=accountView?.member_list?.room===e.room.value && accountView.member_list.members?.find(item=>item.id===e.sender.value);
  if (!member) return;
  await changeKickPermission(e.room.value,member.id,true,e.sender.selectedOptions[0]?.textContent || member.name || member.id);
},"submit");
on("policy",async () => {
  const e=q("policy").elements;
  const prefixes=e.prefixes.value.split("\n").filter(prefix=>prefix.length>0);
  if (!ask("Apply this policy to the configured runtime? Each live run still needs explicit consent.","선택한 런타임에 이 정책을 적용할까요? 실행마다 별도 승인이 필요합니다.")) return;
  await api("/api/runtime/policy",{writes:e.writes.checked,member_directory:e.member_directory.checked,prefixes:prefixes.length?prefixes:null,confirm:true});
  notify(text("Runtime policy saved.","런타임 정책을 저장했습니다.")); await poll();
},"submit");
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
