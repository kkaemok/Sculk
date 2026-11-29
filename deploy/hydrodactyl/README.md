# Hydrodactyl에서 SSH 없이 Sculk 설치

이 Egg는 네이티브 Rust 실행 파일을 빌드합니다. 설치 컨테이너에서만 Rust와 Git을 사용하고 실행 컨테이너에는 Sculk와 Debian 런타임 라이브러리가 필요합니다. 서버 인스턴스에는 systemd나 별도의 프런트엔드 호스팅이 필요하지 않습니다. Egg 형식은 Hydrodactyl 소스의 가져오기 코드와 Pterodactyl 문서에서 확인했습니다. 실제 Hydrodactyl 패널에서의 설치는 검증이 필요합니다. [Hydrodactyl 가져오기 코드](https://github.com/BlueprintFramework/hydrodactyl/blob/56bf4c74d8a2f571fc7fa4dd59f5a52b6705d8f5/app/Services/Eggs/EggParserService.php) · [Pterodactyl 설치 스크립트](https://docs.pterodactyl.io/v1/guides/egg-creation/egg-install-script)

## 패널 관리자 준비

1. 관리자 화면의 **Nests / Eggs**에서 [egg-sculk.json](egg-sculk.json)을 가져옵니다. 패널 버전에 따라 메뉴 이름이 다를 수 있습니다.
2. 이 Egg로 서버를 만들고 관리용 TCP 포트를 할당합니다. 설치는 Rust Bookworm 이미지를, 실행은 glibc 호환성을 확인한 Pelican Debian yolk를 사용합니다. 패널 데몬의 런타임 UID/GID는 비루트여야 합니다. 설치 컨테이너에는 GitHub, Rust 이미지 레지스트리, Cargo 패키지에 대한 outbound 접근과 소스 빌드에 필요한 자원이 있어야 합니다. 빌드 작업은 두 개로 제한합니다. 초기 설치·업데이트 시 수 GiB 임시 디스크를 확보하세요.
3. 관리 전용 서브도메인과 TLS 인증서를 패널 관리자 또는 호스팅 제공업체가 준비합니다. HTTPS 프록시는 컨테이너 할당 포트에 접근할 수 있어야 합니다. 방화벽에서 해당 포트를 프록시만 접근할 수 있게 제한합니다.
4. Startup 변수에서 `SCULK_PUBLIC_ORIGIN`에 `https://sculk.example.com`, `SCULK_TRUSTED_PROXY`에 **컨테이너에서 보이는 프록시의 실제 연결 IP**를 넣습니다. `SERVER_PORT`는 할당값을 사용합니다. 변수는 첫 `sculk.toml` 생성에 사용됩니다. 기존 설정 변경은 파일 관리자로 적용한 뒤 서버를 재시작합니다.
5. `SCULK_MODE=web`으로 시작합니다. 처음 시작할 때만 비공개 콘솔에 10분짜리 일회용 설정 토큰이 표시됩니다. 패널 관리자, 이 서버의 콘솔이나 로그를 볼 권한이 있는 사용자, 호스팅 운영자가 해당 토큰을 볼 수 있습니다. 설정 전에 콘솔 권한을 확인하고 토큰이 노출됐다면 서버를 재시작해 새 토큰을 받으세요.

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
5. **채팅방**에서 선택한 방과 멤버 스냅샷 상태를 확인합니다. 선택할 방을 변경하려면 계정을 중지한 뒤 승인한 ID를 설정에 저장합니다. 목록 조회는 방을 가입하거나 읽음 처리하지 않습니다.
6. **인증**에서 먼저 메시지 한 건 수신을 시작한 후 공식 앱에서 테스트 텍스트를 보냅니다. 이어 전송 테스트의 **방 ID와 전체 텍스트**를 검토하고 **한 번만 전송**을 누릅니다. 결과가 불명확하면 외부에서 메시지 여부를 확인하고 검토 기록을 남깁니다.
7. 계정·방·수신·전송 ACK를 확인한 후 본인이 검증한 프로필을 기록할 수 있습니다. **스크립트**에서 파일을 편집하고 저장·검증합니다. 명령어 테스트와 상시 실행은 별도입니다. 라이브 전송이 필요하면 설정에서 런타임 정책을 열고 실행할 때도 별도로 전송 범위를 승인합니다.
8. **개요**에서 단계와 런타임 카운터를 확인하고 **진단**에서 공유 가능한 JSON을 내려받습니다. 기존 봇은 관리자 로그아웃 후에도 계속 실행됩니다. 계정 인증과 테스트가 아직 진행 중이면 관리자 세션 만료·로그아웃 시 취소됩니다. 프로세스 재시작 뒤 계정 비밀번호를 다시 승인해야 합니다.

현재 실행 파일의 영속 복구 범위는 선택한 한 방입니다. 자동 가입, 네이티브 관리 권한, 무인 비밀번호 보관과 자동 도메인·인증서 발급은 지원하지 않습니다. 테스트의 WRITE ACK는 서버 요청 확인입니다. [웹 보안과 검증 범위](../../docs/web.md) · [계정 운영 절차](../../docs/authentication.md)

## 업데이트와 복구

서버를 중지하고 `sculk.toml`, `scripts/`, `private/`, `data/`를 권한을 포함해 함께 백업합니다. `private/`에는 공개키 설정, 관리자 검증자, 기기 ID와 결과 불명 테스트 전송 기록이 있으므로 접근을 제한합니다. 백업 파일을 관리 페이지에 게시하지 않습니다.

패널에서 `SCULK_COMMIT`을 승인한 전체 커밋 SHA로 정한 후 재설치합니다. 설치가 끝난 뒤에만 `.sculk/current`가 완성된 네이티브 빌드로 이동합니다. 설정과 스크립트 및 데이터는 재설치 전에 패널의 재설치 옵션을 확인해 보존합니다. 패널이 데이터를 삭제하는 옵션을 사용한 경우 백업에서 복원해야 합니다. 롤백하려면 이전 배포 SHA로 재설치합니다. 코드 롤백은 전송 체크포인트를 되돌릴 이유가 되지 않습니다. [체크포인트 복구](../../docs/recovery.md)

CLI 작업이나 Ubuntu/systemd 배포에는 기존 명령을 계속 사용합니다. 호스팅의 연동 콘솔에 실제 TTY가 필요하다는 가정 없이 웹에서 관리자와 계정 승인을 진행할 수 있습니다. [Ubuntu 배포](../../docs/ubuntu.md)

Android Tablet + Direct TCP에서는 **인증된 서버의 동적 주소 사용**을 선택하면 고정 엔드포인트에 `booking-loco.kakao.com:443`만 입력하면 됩니다. CHECKIN 및 채팅 서버 주소는 인증 과정에서 확보되며 공개키 및 TLS 검증은 유지됩니다. 별도 신뢰한 RSA 공개키와 지문은 계속 필요합니다.

최초 로그인에서는 고급 설정을 열지 않고 이메일과 비밀번호를 입력한 뒤, 공개 소스의 고정 RSA 키를 사용하는 기본 프로필에 별도 동의할 수 있습니다. 현재 키의 실서버 유효성은 미검증입니다. 계정 및 채팅방 검증 후 읽기 전용 봇은 바로 시작할 수 있습니다. 연속 전송은 최초 호환성 테스트, 소유자 검증 기록, 호스트 정책 및 실행별 전송 승인 필요 조건을 유지합니다.
