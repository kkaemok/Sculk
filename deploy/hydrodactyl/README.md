# Hydrodactyl에서 SSH 없이 Sculk 설치

이 Egg는 네이티브 Rust 실행 파일을 빌드합니다. 설치 컨테이너에서만 Rust와 Git을 사용하고 실행 컨테이너에는 Sculk와 Debian 런타임 라이브러리가 필요합니다. 서버 인스턴스에는 systemd나 별도의 프런트엔드 호스팅이 필요하지 않습니다. Egg 형식은 Hydrodactyl 소스의 가져오기 코드와 Pterodactyl 문서에서 확인했습니다. 실제 Hydrodactyl 패널에서의 설치는 검증이 필요합니다. [Hydrodactyl 가져오기 코드](https://github.com/BlueprintFramework/hydrodactyl/blob/56bf4c74d8a2f571fc7fa4dd59f5a52b6705d8f5/app/Services/Eggs/EggParserService.php) · [Pterodactyl 설치 스크립트](https://docs.pterodactyl.io/v1/guides/egg-creation/egg-install-script)

## 패널 관리자 준비

1. 관리자 화면의 **Nests / Eggs**에서 [egg-sculk.json](egg-sculk.json)을 가져옵니다. 패널 버전에 따라 메뉴 이름이 다를 수 있습니다.
2. 이 Egg로 서버를 만들고 관리용 TCP 포트를 할당합니다. 설치는 Rust Bookworm 이미지를, 실행은 glibc 호환성을 확인한 Pelican Debian yolk를 사용합니다. 패널 데몬의 런타임 UID/GID는 비루트여야 합니다. 설치 컨테이너에는 GitHub, Rust 이미지 레지스트리, Cargo 패키지에 대한 outbound 접근과 소스 빌드에 필요한 자원이 있어야 합니다. 빌드 작업은 두 개로 제한합니다. 초기 설치·업데이트 시 수 GiB 임시 디스크를 확보하세요.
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

## CLI에서 관리자 비밀번호 설정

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

## 업데이트와 복구

서버를 중지하고 `sculk.toml`, `scripts/`, `private/`, `data/`를 권한을 포함해 함께 백업합니다. `private/`에는 공개키 설정, 관리자 검증자, 기기 ID와 결과 불명 테스트 전송 기록이 있으므로 접근을 제한합니다. 백업 파일을 관리 페이지에 게시하지 않습니다.

패널에서 `SCULK_BRANCH=main`을 지정하고 `SCULK_COMMIT`에 검증된 `main`의 전체 커밋 SHA를 입력한 후 재설치합니다. 기기 파일 옆의 `.recovery.json`과 방 체크포인트를 백업에 포함하세요. 설치가 끝난 뒤에만 `.sculk/current`가 완성된 네이티브 빌드로 이동합니다. 설정과 스크립트 및 데이터는 재설치 전에 패널의 재설치 옵션을 확인해 보존합니다. 패널이 데이터를 삭제하는 옵션을 사용한 경우 백업에서 복원해야 합니다. 롤백하려면 이전 배포 SHA로 재설치합니다. 코드 롤백은 전송 체크포인트를 되돌릴 이유가 되지 않습니다. [체크포인트 복구](../../docs/recovery.md)

CLI 작업이나 Ubuntu/systemd 배포에는 기존 명령을 계속 사용합니다. 호스팅의 연동 콘솔에 실제 TTY가 필요하다는 가정 없이 웹에서 관리자와 계정 승인을 진행할 수 있습니다. [Ubuntu 배포](../../docs/ubuntu.md)

Android Tablet + Direct TCP에서는 **인증된 서버의 동적 주소 사용**을 선택하면 고정 엔드포인트에 `booking-loco.kakao.com:443`만 입력하면 됩니다. CHECKIN 및 채팅 서버 주소는 인증 과정에서 확보되며 공개키 및 TLS 검증은 유지됩니다. 별도 신뢰한 RSA 공개키와 지문은 계속 필요합니다.

최초 로그인에서는 고급 설정을 열지 않고 이메일과 비밀번호를 입력한 뒤, 공개 소스의 고정 RSA 키를 사용하는 기본 프로필에 별도 동의할 수 있습니다. 현재 키의 실서버 유효성은 미검증입니다. 계정 및 채팅방 검증 후 읽기 전용 봇은 바로 시작할 수 있습니다. 연속 전송은 최초 호환성 테스트, 소유자 검증 기록, 호스트 정책 및 실행별 전송 승인 필요 조건을 유지합니다.

## 계정 연결 복구

봇 중지 또는 스크립트 재로드 후에도 정상 계정 연결이 유지됩니다. 접속이
끊기면 Sculk은 일시적인 연결 오류만 제한적으로 복구합니다. 복구 한도와
서버 거절 기록은 기기 파일 옆의 `<device_file>.recovery.json`에 남으며,
패널에서 서버를 다시 시작해도 자동 해제되지 않습니다. 계정 제한이나 강제
세션 종료가 보고되면 공식 앱에서 계정 상태를 먼저 확인하세요. 의도적인
재승인을 하기 전에는 그 상태 파일과 방 체크포인트를 함께 보존하세요.
패널의 반복 재시작으로 인증 오류를 처리하지 마세요. [복구 절차](../../docs/recovery.md)
