# Hydrodactyl에서 SSH 없이 Sculk 설치

이 Egg는 GitHub의 검증된 Linux x86-64 또는 AArch64 릴리스를 내려받아 설치합니다. 최초 설치, 재설치, 시작 모두 Git과 Rust 도구가 필요 없습니다. 설치 컨테이너는 Debian Bookworm Slim을, 실행 컨테이너는 Debian 기반 Pelican yolk를 사용합니다. 서버 인스턴스에는 systemd나 프런트엔드 호스팅이 필요하지 않습니다. Egg의 설치 스크립트와 시작 명령은 네이티브 Debian 컨테이너에서 검증합니다. 호스팅 패널의 가져오기 및 볼륨 보존 동작은 사용하는 패널에서 확인하세요. [Hydrodactyl 가져오기 코드](https://github.com/BlueprintFramework/hydrodactyl/blob/56bf4c74d8a2f571fc7fa4dd59f5a52b6705d8f5/app/Services/Eggs/EggParserService.php) · [Pterodactyl 설치 스크립트](https://docs.pterodactyl.io/v1/guides/egg-creation/egg-install-script)

## 패널 관리자 준비

1. 관리자 화면의 **Nests / Eggs**에서 [egg-sculk.json](egg-sculk.json)을 가져옵니다. 패널 버전에 따라 메뉴 이름이 다를 수 있습니다.
2. 이 Egg로 서버를 만들고 관리용 TCP 포트를 할당합니다. 패널의 비루트 런타임 UID/GID가 서버 볼륨을 소유해야 합니다. 설치 컨테이너에서 Debian 패키지 미러와 아래 GitHub 주소로 나가는 트래픽을 허용하세요. Debian 설치 컨테이너는 필요한 경우 `curl`과 CA 인증서만 설치한 뒤 런타임 UID/GID로 전환하여 서버 볼륨에 씁니다. 설치 중에는 임시 부트스트랩 파일과 새 릴리스를 저장할 공간이 필요합니다. 바이너리 하나의 상한은 64 MiB입니다.
3. 관리 전용 서브도메인과 TLS 인증서를 패널 관리자 또는 호스팅 제공업체가 준비합니다. HTTPS 프록시는 컨테이너 할당 포트에 접근할 수 있어야 합니다. 방화벽에서 해당 포트를 프록시만 접근할 수 있게 제한합니다.
4. Startup 변수에서 `SCULK_PUBLIC_ORIGIN`에 `https://sculk.example.com`, `SCULK_TRUSTED_PROXY`에 **컨테이너에서 보이는 프록시의 실제 연결 IP**를 넣습니다. `SERVER_PORT`는 할당값을 사용합니다. 변수는 첫 `sculk.toml` 생성에 사용됩니다. 기존 설정 변경은 파일 관리자로 적용한 뒤 서버를 재시작합니다.
5. `SCULK_MODE=web`으로 시작합니다. 관리자 비밀번호가 없으면 시작할 때 비공개 콘솔에 10분짜리 일회용 설정 토큰이 표시됩니다. 패널 관리자, 이 서버의 콘솔이나 로그를 볼 권한이 있는 사용자, 호스팅 운영자가 해당 토큰을 볼 수 있습니다. 설정 전에 콘솔 권한을 확인하고 토큰이 노출됐다면 서버를 재시작해 새 토큰을 받으세요.

전용 서브도메인의 Nginx 예시입니다. 인증서 경로, 할당 주소와 포트는 환경에 맞게 지정합니다. HTTP 쪽에서 HTTPS로 리다이렉트하는 설정은 프록시에 추가합니다.

```nginx
server {
    listen 443 ssl;
    server_name sculk.example.com;
    ssl_certificate /etc/ssl/sculk/fullchain.pem;
    ssl_certificate_key /etc/ssl/sculk/privkey.pem;

    location / {
        proxy_pass http://10.1.0.14:8080;
        proxy_http_version 1.1;
        proxy_set_header Host sculk.example.com;
        proxy_set_header X-Forwarded-Proto https;
        proxy_set_header Forwarded "";
        proxy_set_header X-Forwarded-For "";
        client_max_body_size 96k;
        client_body_timeout 5s;
    }
}
```

웹 관리 트래픽은 위 HTTPS 경로를 사용합니다. 계정 인증은 외부 Kakao HTTPS에 대한 outbound 연결이 필요합니다. LOCO는 별도로 승인된 TCP 목적지와 포트 또는 명시한 HTTP CONNECT 프록시가 필요합니다. 포트 할당은 outbound 접근을 보장하지 않습니다. 미디어 연결은 지원 범위가 확인될 때까지 열 필요가 없습니다.

## 브라우저에서 첫 실행

1. 전용 HTTPS 주소를 열고 설정 토큰과 별도의 Sculk 관리자 비밀번호로 등록합니다. 카카오톡 비밀번호는 관리자 비밀번호나 Egg 변수에 입력하지 않습니다.
2. **인증**에서 본인 계정 이메일을 입력합니다. 최초 실행에는 고급 연결 설정에서 독립적으로 확인한 PKCS#1 DER 공개키와 SHA-256 지문, 승인 엔드포인트를 등록합니다. 문서화된 기기 메타데이터가 기본값으로 표시되지만 실제 호환성을 보장하지 않습니다. 계정 ID는 입력하지 않습니다.
3. 설정 저장 시 로컬 검증이 자동 실행됩니다. **네트워크 사전 확인**을 승인하면 지정된 TCP/CONNECT 경로만 검사합니다.
4. **인증**에서 본인 계정 접근을 승인하고 카카오톡 비밀번호를 제출합니다. HTTPS 인증과 LOGINLIST에서 확인된 계정 ID는 자동 저장됩니다. 채팅방 ID를 비워 두면 읽기 전용 방 목록이 표시되며, 선택한 방을 명시적으로 승인하면 현재 세션에서 확인 후 ID가 자동 저장됩니다. 등록 승인이 필요한 경우 **기기 등록 승인**을 선택하고 화면에 나타난 코드를 공식 카카오톡 앱에서 처리합니다. 이를 로그나 지원 요청에 복사하지 않습니다.
5. **채팅방**에서 검증 대상 방을 선택한 뒤 운영할 방을 최대 16개 선택합니다. 개요에서 봇을 시작하며 선택한 방의 전송 범위를 승인합니다. 실행 중 승인된 방을 개별적으로 켜거나 끌 수 있습니다. 목록 조회는 방에 가입하거나 읽음 처리하지 않습니다.
6. **인증**에서 먼저 메시지 한 건 수신을 시작한 후 공식 앱에서 테스트 텍스트를 보냅니다. 이어 전송 테스트의 **방 ID와 전체 텍스트**를 검토하고 **한 번만 전송**을 누릅니다. 결과가 불명확하면 외부에서 메시지 여부를 확인하고 검토 기록을 남깁니다.
7. 계정·방·수신·전송 ACK를 확인한 후 본인이 검증한 프로필을 기록할 수 있습니다. **스크립트**에서 파일을 편집하고 저장·검증합니다. 명령어 테스트와 상시 실행은 별도입니다. 라이브 전송이 필요하면 설정에서 런타임 정책을 열고 실행할 때도 별도로 전송 범위를 승인합니다.
8. **개요**에서 단계와 런타임 카운터를 확인하고 **진단**에서 공유 가능한 JSON을 내려받습니다. 기존 봇은 관리자 로그아웃 후에도 계속 실행됩니다. 계정 인증과 테스트가 아직 진행 중이면 관리자 세션 만료·로그아웃 시 취소됩니다. 프로세스 재시작 뒤 계정 비밀번호를 다시 승인해야 합니다.

웹 봇은 승인된 최대 16개 방을 한 연결에서 운영하며 방별 체크포인트를 유지합니다. CLI와 명령어 검증은 단일 방으로 유지됩니다. 자동 가입, 네이티브 관리 권한, 무인 비밀번호 보관과 자동 도메인·인증서 발급은 지원하지 않습니다. 테스트의 WRITE ACK는 서버 요청 확인입니다. [웹 보안과 검증 범위](../../docs/web.md) · [계정 운영 절차](../../docs/authentication.md)

## 실행 중 서버 콘솔 사용

Hydrodactyl 또는 Pterodactyl 서버 콘솔에서 다음 명령을 입력하세요.
관리 명령은 모두 `sculk`로 시작합니다. 공백이 들어간 인자는 따옴표로 묶을
수 있으며 한글과 이모지를 지원합니다.

```text
sculk help
sculk status
sculk account status
sculk rooms list
sculk script check
sculk script reload
sculk bot stop
sculk bot start
sculk bot restart
sculk update check
sculk update apply
```

봇 시작·재시작은 이미 확인된 계정과 승인된 방에서 읽기 전용으로 실행합니다.
재시작은 활성화한 채팅방을 유지하며 정상 계정 연결을 다시 로그인하지 않고
재사용합니다. 전송 승인과 카카오톡 로그인, 기기 확인은 브라우저에서 진행합니다.
`sculk account disconnect`는 계정 연결 자체를 종료합니다.

관리자 비밀번호를 바꾸려면 브라우저의 **설정 → 관리자 비밀번호**를 사용하세요.
로그인할 수 없으면 비공개 콘솔에서 `sculk password reset`을 입력하고 로그인
페이지를 새로 고칩니다. **관리자 비밀번호 재설정 토큰 사용**에서 5분짜리
일회용 토큰과 새 비밀번호를 입력하세요. 현재 비밀번호가 설정되지 않았다면
`sculk password set`으로 처음 설정할 토큰을 다시 받을 수 있습니다.
비밀번호는 브라우저의 비밀번호 입력란에만 넣으세요. 변경이 완료되면 기존
관리자 세션과 설정 토큰이 만료됩니다.

`sculk update apply`는 바이너리를 준비하고 다음 시작에서 활성화합니다.
현재 실행은 유지됩니다. 고정 버전과 롤백 중지 설정은 계속 적용됩니다.
이전 미리보기 런처를 설치한 서버는 새 Egg로 한 번 재설치하면 콘솔에서
준비한 업데이트를 다음 시작 시 적용할 수 있습니다.
[전체 명령 및 실행 모드](../../docs/web.md#administrative-console)

## 중지 상태에서 CLI로 관리자 비밀번호 설정

웹 기능을 포함한 Sculk 바이너리로 브라우저의 최초 설정 토큰 없이 관리자
비밀번호를 만들 수 있습니다. 예시는 Egg가 설치한 바이너리를 사용합니다.
호스트 관리자의 신뢰할 수 있는 셸에서 서버 볼륨을 열고, 웹 프로세스와
동일한 UID로 실행하세요. 설정 파일이 다른 경우 `--config` 경로를 바꾸세요.
최초 기동 전 `sculk.toml`이 아직 없다면 `./.sculk/current/sculk init`으로
만든 뒤 위의 할당 포트와 HTTPS 프록시 값으로 `[web]` 설정을 추가하세요.
[웹 설정 예시](../../docs/web.md)

```sh
cd /home/container
./.sculk/current/sculk --config sculk.toml panel password status
./.sculk/current/sculk --config sculk.toml panel password set
./.sculk/current/sculk --config sculk.toml panel password reset
```

- `status`는 `sculk.toml` 옆의 `private/web-admin.json`에 유효한 관리자
  검증 파일이 있는지 확인합니다. 서버가 실행 중이어도 사용할 수 있습니다.
- `set`은 숨김 입력으로 두 번 확인합니다. 제어 문자를 제외하고 UTF-8 기준
  14~256바이트를 입력하세요. 관리형 배포에서는 신뢰할 수 있는 비밀 관리
  도구의 출력을 `panel password set --stdin`에 연결할 수 있습니다. 입력은 한
  줄과 EOF로 끝내며 마지막 줄바꿈은 선택 사항입니다.
- `reset`은 난수로 새 비밀번호를 만들고 기록되지 않는 전용 TTY에 한 번
  표시합니다. 일반 패널 콘솔과 Startup 변수에는 비밀번호를 넣지 마세요.
  전용 셸과 안전한 입력 채널을 사용할 수 없으면 브라우저 최초 설정을 사용하세요.

변경하기 전에 웹 서버를 중지하세요. `set`과 `reset`은 `private/web.lock`이
사용 중이면 실패합니다. 웹 서버를 다시 시작하면 이전 관리자 세션과 설정
토큰은 사용할 수 없습니다. 이 명령은 웹 관리자 검증 파일만 변경합니다.
[웹 운영 문서](../../docs/web.md#manage-the-administrator-password-locally)

## 자동 시작 업데이트와 롤백

서버를 중지하고 `sculk.toml`, `scripts/`, `private/`, `data/`를 권한을 포함해 함께 백업합니다. `private/`에는 공개키 설정, 관리자 검증자, 기기 ID와 결과 불명 테스트 전송 기록이 있으므로 접근을 제한합니다. 백업 파일을 관리 페이지에 게시하지 않습니다.

1. 기존 서버는 중지하고 새 Egg를 가져온 뒤 **기존 서버 볼륨을 보존**하는 옵션으로 한 번 재설치합니다. 이전 Egg가 `No space left on device`로 실패한 경우에도 같은 볼륨으로 재설치할 수 있습니다. 기존 서버에 이미지나 시작 명령을 지정했다면 둘 다 새 Egg의 값으로 바꾸세요. 일부 오래된 Pterodactyl Debian 이미지에는 릴리스에 필요한 glibc가 없습니다. 설치 단계는 `SCULK_BRANCH`를 사용하지 않습니다. 설정과 스크립트, 관리자 검증 파일, 기기 ID, 계정 복구 원장, SQLite, 방 체크포인트는 설치 프로그램이 읽거나 변경하지 않습니다.
2. 일반 자동 업데이트에는 `SCULK_REPOSITORY=https://github.com/kkaemok/Sculk`, `SCULK_AUTO_UPDATE=true`, `SCULK_UPDATE_CHANNEL=main`을 사용하고 `SCULK_VERSION`과 `SCULK_COMMIT`을 비워 둡니다. 자동 업데이트를 끄려면 `SCULK_AUTO_UPDATE=false`를 지정합니다.
3. 서버를 시작합니다. 런처는 성공한 `main` 배포를 조회하며 현재 커밋의 후속 커밋에서만 Linux x86-64 또는 AArch64 바이너리를 받습니다. GitHub 조회와 다운로드를 합쳐 30초로 제한하며 실행 파일 상한은 64 MiB입니다. 업데이트에는 `api.github.com`, `github.com`, GitHub 릴리스 파일 호스트 `release-assets.githubusercontent.com` 또는 `objects.githubusercontent.com`에 대한 HTTPS outbound 연결이 필요합니다. 조회나 검증이 실패하면 기존 버전으로 시작합니다.
4. 릴리스를 고정하려면 `SCULK_VERSION=v0.2.0`처럼 공개된 정확한 버전을 입력하세요. 개발 빌드도 `v0.2.0+dev.42.1` 형식의 전체 이름으로 고정할 수 있습니다. 기존 커밋 방식은 `SCULK_COMMIT`에 전체 소문자 SHA를 입력합니다. 두 값을 동시에 설정하면 설치와 시작이 거부됩니다. 이미 활성화된 버전 고정 또는 설치된 커밋 고정은 시작 시 네트워크를 사용하지 않습니다. 다운로드나 검증이 실패하면 설치는 실패로 표시되고 기존 실행 파일과 데이터는 보존됩니다.

이전 Egg의 런처에서 버전 고정을 사용하려면 새 Egg로 데이터 보존 재설치를
한 번 실행하세요. 새 설치 스크립트는 해시를 고정한 기존 부트스트랩으로
최신 호환 설치기를 임시 공간에 받아 현재 서버 볼륨에 적용합니다.
설치기와 최신 릴리스는 모두 GitHub에서 검증합니다. 기존 커밋 기반 배포도
계속 선택할 수 있습니다. 웹 패널 **설정 → 업데이트**와 호스팅 콘솔의
`sculk version`, `sculk update check`, `sculk update apply`에서 버전과
업데이트 상태를 확인할 수 있습니다. 준비된 업데이트는 다음 시작에 활성화됩니다.

완성된 릴리스는 `.sculk/releases/<SHA>`에 저장됩니다. `.sculk/current`는
원자적으로 교체되고 `.sculk/previous`는 직전 설치를 가리킵니다. 서버를 중지한
뒤 패널에서 `SCULK_AUTO_UPDATE=false`와 이전 SHA를 `SCULK_COMMIT`으로 지정해
재설치 없이 롤백할 수 있습니다. 호스트의 신뢰된 셸을 사용하는 경우 서버
볼륨에서 웹과 같은 UID로 아래 명령을 실행할 수도 있습니다. 이전 고정값이
있으면 롤백 전에 패널에서 비워 주세요.

```sh
cd /home/container
./.sculk/launcher panel-release rollback
# 자동 업데이트를 다시 허용할 때 서버를 중지한 상태에서 실행
./.sculk/launcher panel-release resume
```

런처는 시작 시 한 번만 갱신을 검사하며 자체 재시작을 하지 않습니다.
`rollback`은 다음 시작에서 같은 업데이트가 다시 적용되지 않도록 자동
업데이트를 일시 중지합니다. 새 버전에서 운영 문제가 생겼다면 패널의 반복
재시작을 중지하고 위 절차로 롤백하세요. 업데이트와 코드 롤백은
`sculk.toml`, 스크립트, 관리자 검증 파일, 기기 ID, 기기 파일 옆
`.recovery.json`, SQLite, 방 체크포인트를 그대로 사용합니다. 카카오 계정
재승인은 기존 절차에 따릅니다. [체크포인트 복구](../../docs/recovery.md)

### 배포 검증

GitHub Actions는 기본 오프라인 검사와 두 네이티브 아키텍처의 테스트를
통과한 뒤 Debian 런타임 컨테이너에서 바이너리를 실행합니다. 배포에는
커밋, 워크플로 실행 번호와 시도 번호가 들어간 전용 태그, 의미 버전과 빌드 번호가 들어간 `distribution.json`,
아키텍처별 바이너리, `egg-sculk.json`과 GitHub 빌드 증명이 포함됩니다. 기존 태그나 배포
파일은 워크플로에서 덮어쓰지 않습니다. 재실행이 필요하면 두 바이너리를
같은 시도에서 만들도록 **전체 작업 재실행**을 사용하세요.

Docker가 있는 개발 환경에서 `python3 scripts/hydrodactyl-install-smoke.py`를
실행하면 새 설치, 고정 버전으로 이전, 다운로드 중단, 시작 시 업데이트와
롤백을 임시 볼륨에서 재현합니다. 이 검사는 공개 GitHub 릴리스를 사용합니다.

Egg는 먼저 JSON에 고정된 부트스트랩 릴리스의 바이너리를 내려받고 파일 크기,
SHA-256, 내장 커밋을 확인합니다. 설치와 업데이트는 동일한 검증 코드를 사용합니다.
이 코드는 HTTPS로 받은 GitHub의 성공 실행 기록과 Git 태그 객체에서 해시와
크기를 읽고, 릴리스 파일 서버에서 따로 받은 바이너리와 비교합니다.
아키텍처와 내장 커밋을 확인하고 제한 시간 안에 로컬 실행 검사도 합니다.
이 자동 확인은 GitHub 저장소 및 API를 신뢰합니다. 별도로 빌드 증명을
확인하려면 관리 워크스테이션에서 GitHub CLI를 사용하세요.

워크스페이스 버전을 바꾸려면 개발 환경에서 `Cargo.toml`의
`workspace.package.version`을 올린 뒤 `python3 scripts/release-metadata.py sync`로
내부 의존성과 잠금 파일을 동기화하세요. 해당 버전의 첫 검증된 `main`
빌드에 정식 버전 태그가 붙고, 이후 빌드에는 GitHub의 증가하는 실행 번호와
시도 번호가 붙습니다. 릴리스 노트와 함께 배포되는 변경 이력은 Git에서 생성됩니다.
자동 업데이트는 커밋의 후손 여부와 버전·빌드 순서를 모두 검사합니다.
이전 릴리스는 명시적인 핀이나 롤백으로 선택할 수 있습니다.

```sh
gh attestation verify sculk-linux-x86_64 --repo kkaemok/Sculk   --signer-workflow kkaemok/Sculk/.github/workflows/distribution.yml   --source-ref refs/heads/main
```

CLI 작업이나 Ubuntu/systemd 배포에는 기존 명령을 계속 사용합니다. 호스팅의 연동 콘솔에 실제 TTY가 필요하다는 가정 없이 웹에서 관리자와 계정 승인을 진행할 수 있습니다. [Ubuntu 배포](../../docs/ubuntu.md)

Android Tablet + Direct TCP에서는 **인증된 서버의 동적 주소 사용**을 선택하면 고정 엔드포인트에 `booking-loco.kakao.com:443`만 입력하면 됩니다. CHECKIN 및 채팅 서버 주소는 인증 과정에서 확보되며 공개키 및 TLS 검증은 유지됩니다. 별도 신뢰한 RSA 공개키와 지문은 계속 필요합니다.

최초 로그인에서는 고급 설정을 열지 않고 이메일과 비밀번호를 입력한 뒤, 공개 소스의 고정 RSA 키를 사용하는 기본 프로필에 별도 동의할 수 있습니다. 현재 키의 실서버 유효성은 미검증입니다. 계정 및 채팅방 검증 후 읽기 전용 봇은 바로 시작할 수 있습니다. 연속 전송은 최초 호환성 테스트, 소유자 검증 기록, 호스트 정책 및 실행별 전송 승인 필요 조건을 유지합니다.

## 계정 인증 상태 확인

웹의 **계정** 화면 또는 서버 콘솔의 `sculk account status`에서 마지막 요청,
현재 단계와 시각, LOGINLIST 전송 상태를 확인하세요. `sculk account recovery status`
는 저장된 제한 사유와 시도 횟수 및 기록 시각을 읽기 전용으로 표시합니다.
원인을 기록하지 않았던 이전 버전의 제한은 확인 가능한 값만 표시합니다.

관리자 로그인 대기, 사전 확인 대기, 계정 시작 대기, 복구 제한과 외부 제공자의
거부는 별도로 표시됩니다. 제출 응답이 끊겼다면 먼저 상태를 새로고침하세요.
공식 앱에서 계정 확인이 필요한 경우 안내에 따르고 복구 기록은 보존하세요.
[상세 복구 절차](../../docs/recovery.md#operator-intervention-and-restart)

## 계정 연결 복구

봇 중지 또는 스크립트 재로드 후에도 정상 계정 연결이 유지됩니다. 접속이
끊기면 Sculk은 일시적인 연결 오류만 제한적으로 복구합니다. 복구 한도와
서버 거절 기록은 기기 파일 옆의 `<device_file>.recovery.json`에 남으며,
패널에서 서버를 다시 시작해도 자동 해제되지 않습니다. 계정 제한이나 강제
세션 종료가 보고되면 공식 앱에서 계정 상태를 먼저 확인하세요. 의도적인
재승인을 하기 전에는 그 상태 파일과 방 체크포인트를 함께 보존하세요.
패널의 반복 재시작으로 인증 오류를 처리하지 마세요. [복구 절차](../../docs/recovery.md)
