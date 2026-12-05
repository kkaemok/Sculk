# Hydrodactyl에서 SSH 없이 Sculk 설치

이 Egg는 GitHub Releases에서 검증된 Linux x86-64 또는 AArch64 정식 릴리스를 내려받습니다. 설치와 실행에는 Egg에 등록된 **Debian** 이미지를 사용합니다. 설치 훅은 같은 볼륨에 `start.sh`, `sculk`, `version.json`이 생기고 바이너리 실행 검사가 성공한 뒤 완료됩니다. 시작 명령은 `bash start.sh`입니다. [Hydrodactyl 가져오기 코드](https://github.com/BlueprintFramework/hydrodactyl/blob/56bf4c74d8a2f571fc7fa4dd59f5a52b6705d8f5/app/Services/Eggs/EggParserService.php) · [Pterodactyl 설치 스크립트](https://docs.pterodactyl.io/v1/guides/egg-creation/egg-install-script)

## 패널 관리자 준비

1. 관리자 화면의 **Nests / Eggs**에서 [egg-sculk.json](egg-sculk.json)을 가져옵니다. 패널 버전에 따라 메뉴 이름이 다를 수 있습니다.
2. 이 Egg로 서버를 만들고 관리용 TCP 포트를 할당합니다. 설치 시 볼륨이 root 소유여도 됩니다. Wings는 기본값인 `system.check_permissions_on_boot=true`에서 시작 전에 노드의 런타임 UID/GID를 적용합니다. Sculk은 시작 시 비루트 UID로 실행됩니다. 설치와 시작에는 GitHub와 릴리스 파일 호스트로 나가는 HTTPS만 필요합니다. 필요한 도구는 Debian 이미지에 포함되어 있습니다. 다운로드와 검증이 끝나기까지 새 바이너리 한 개를 저장할 공간을 확보하세요. 바이너리 상한은 64 MiB입니다.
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
2. **계정**에서 본인 계정 이메일을 입력합니다. 최초 실행에는 고급 연결 설정에서 독립적으로 확인한 PKCS#1 DER 공개키와 SHA-256 지문, 승인 엔드포인트를 등록합니다. 문서화된 기기 메타데이터가 기본값으로 표시되지만 실제 호환성을 보장하지 않습니다. 계정 ID는 입력하지 않습니다.
3. 설정 저장 시 로컬 검증이 자동 실행됩니다. **네트워크 사전 확인**을 승인하면 지정된 TCP/CONNECT 경로만 검사합니다.
4. **계정**에서 본인 계정 접근을 승인하고 카카오톡 비밀번호를 제출합니다. HTTPS 인증과 LOGINLIST에서 확인된 계정 ID는 자동 저장됩니다. 채팅방 ID를 비워 두면 읽기 전용 방 목록이 표시되며, 선택한 방을 명시적으로 승인하면 현재 세션에서 확인 후 ID가 자동 저장됩니다. 등록 승인이 필요한 경우 **기기 등록 승인**을 선택하고 화면에 나타난 코드를 공식 카카오톡 앱에서 처리합니다. 이를 로그나 지원 요청에 복사하지 않습니다.
5. **채팅방**에서 검증 대상 방을 선택한 뒤 운영할 방을 최대 16개 선택합니다. 개요에서 봇을 시작하며 선택한 방의 전송 범위를 승인합니다. 실행 중 승인된 방을 개별적으로 켜거나 끌 수 있습니다. 목록 조회는 방에 가입하거나 읽음 처리하지 않습니다.
6. **계정**에서 먼저 메시지 한 건 수신을 시작한 후 공식 앱에서 테스트 텍스트를 보냅니다. 이어 전송 테스트의 **방 ID와 전체 텍스트**를 검토하고 **한 번만 전송**을 누릅니다. 결과가 불명확하면 외부에서 메시지 여부를 확인하고 검토 기록을 남깁니다.
7. 계정·방·수신·전송 ACK를 확인한 후 본인이 검증한 프로필을 기록할 수 있습니다. **스크립트**에서 파일을 편집하고 저장·검증합니다. 명령어 테스트와 상시 실행은 별도입니다. 라이브 전송이 필요하면 설정에서 런타임 정책을 열고 실행할 때도 별도로 전송 범위를 승인합니다.
8. **개요**에서 단계와 런타임 카운터를 확인하고 **콘솔 → 정제 JSON 내보내기**에서 공유 가능한 JSON을 내려받습니다. 기존 봇은 관리자 로그아웃 후에도 계속 실행됩니다. 계정 인증과 테스트가 아직 진행 중이면 관리자 세션 만료·로그아웃 시 취소됩니다. 프로세스 재시작 뒤 계정 비밀번호를 다시 승인해야 합니다.

웹 봇은 승인된 최대 16개 방을 한 연결에서 운영하며 방별 체크포인트를 유지합니다. CLI와 명령어 검증은 단일 방으로 유지됩니다. 자동 가입, 네이티브 관리 권한, 무인 비밀번호 보관과 자동 도메인·인증서 발급은 지원하지 않습니다. 테스트의 WRITE ACK는 서버 요청 확인입니다. [웹 보안과 검증 범위](../../docs/web.md) · [계정 운영 절차](../../docs/authentication.md)

## 웹 패널 관리

개요에서 봇과 계정 상태를 확인하고 채팅방에서 운영할 방을 선택합니다.
스크립트 화면에서 파일을 편집하고 저장한 뒤 검증합니다. 계정 화면에는
인증 단계, 기기 승인, 제공자 응답과 저장된 복구 제한이 표시됩니다.
설정에서 화면 테마, 한국어·영어, 관리자 비밀번호, 런타임 정책과 업데이트를
관리합니다.

웹의 **콘솔**도 호스팅 콘솔과 같은 `sculk` 명령을 실행합니다. Tab은 명령을
완성하고 방향키는 인자 없이 실행한 명령을 불러옵니다. 비밀번호와 기기 승인
코드는 계정 또는 설정 화면에만 입력하세요. **화면 지우기**는 해당 브라우저의
표시에만 적용됩니다.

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
기존 서버는 새 Egg로 데이터 보존 재설치를 한 번 실행하세요.
[전체 명령 및 실행 모드](../../docs/web.md#administrative-console)

## 중지 상태에서 CLI로 관리자 비밀번호 설정

웹 기능을 포함한 Sculk 바이너리로 브라우저의 최초 설정 토큰 없이 관리자
비밀번호를 만들 수 있습니다. 예시는 Egg가 설치한 바이너리를 사용합니다.
호스트 관리자의 신뢰할 수 있는 셸에서 서버 볼륨을 열고, 웹 프로세스와
동일한 UID로 실행하세요. 설정 파일이 다른 경우 `--config` 경로를 바꾸세요.
최초 기동 전 `sculk.toml`이 아직 없다면 `./sculk init`으로
만든 뒤 위의 할당 포트와 HTTPS 프록시 값으로 `[web]` 설정을 추가하세요.
[웹 설정 예시](../../docs/web.md)

```sh
cd /home/container
./sculk --config sculk.toml panel password status
./sculk --config sculk.toml panel password set
./sculk --config sculk.toml panel password reset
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

## 이전, 자동 업데이트와 롤백

1. 서버를 중지하고 `sculk.toml`, `scripts/`, `private/`, `data/`를 권한과 함께 백업합니다. 새 Egg를 가져온 뒤 **기존 서버 볼륨을 보존**하는 옵션으로 한 번 재설치하세요. 이전 설치가 실패했거나 `.sculk/launcher`가 없던 서버도 같은 방법을 사용합니다.
2. 기존 서버에 이미지나 시작 명령을 별도로 지정했다면 새 Egg의 **Debian** 이미지와 `bash start.sh`를 적용하세요. 이전에 저장한 커밋 및 저장소 설정은 설치와 시작에 영향을 주지 않습니다.
3. `SCULK_AUTO_UPDATE=true`와 빈 `SCULK_VERSION`으로 시작하면 최신 정식 릴리스를 확인합니다. 특정 정식 릴리스에는 `SCULK_VERSION=v0.4.0`처럼 버전만 입력하세요. 같은 고정 버전이 설치되어 있으면 네트워크 확인을 생략합니다.
4. 실행 중 `sculk version` 또는 웹 패널 **설정 → 업데이트**에서 버전을 확인합니다. `sculk update check`는 설치 가능한 버전을 확인하고 `sculk update apply`는 다음 시작에 적용할 바이너리를 준비합니다. 직전 버전으로 돌아가려면 콘솔에서 `sculk update rollback`을 실행한 뒤 재시작하세요. `sculk update resume`으로 자동 갱신 보류를 해제합니다.

설치와 업데이트는 `start.sh`에서 같은 검증을 거칩니다. 최신 매니페스트는
[GitHub Releases](https://github.com/kkaemok/Sculk/releases/latest/download/distribution.json)에서
확인하며, 바이너리는 확인한 정식 버전의 태그에서 받습니다. 버전 순서, 용량,
SHA-256, 아키텍처, 바이너리에 내장된 릴리스 ID와 로컬 실행을 검사한 뒤
`sculk`를 교체합니다. 설치 버전은 `version.json`, 이전 실행 파일은
`sculk.previous`에 남습니다. 다운로드 오류는 검증된 기존 실행 파일에
영향을 주지 않습니다. 기존 실행 파일이 없는 경우 콘솔에 설치 오류가 표시됩니다.

GitHub와 릴리스 파일 호스트로 HTTPS 송신을 허용하세요. 계정 인증 및 LOCO
경로는 별도로 관리됩니다. 업데이트와 롤백은 설정, 스크립트, 관리자 검증 파일,
기기 ID, 복구 원장, SQLite, 채팅방 체크포인트를 그대로 사용합니다.
[체크포인트 복구](../../docs/recovery.md)

### 배포 검증

GitHub Actions는 네이티브 x86-64 및 AArch64 Debian에서 바이너리, Egg 설치와
시작 명령을 검사합니다. 정식 릴리스에는 두 바이너리, `distribution.json`,
`egg-sculk.json`, Git 이력으로 생성한 변경 내역과 빌드 증명이 포함됩니다.
기존 릴리스 태그와 자산은 유지합니다. 같은 워크스페이스 버전의 후속 개발
빌드는 별도 사전 릴리스로 게시됩니다.

Docker가 있는 개발 환경에서 `python3 scripts/hydrodactyl-install-smoke.py /path/to/sculk`를
실행하면 내보낸 Egg를 임시 볼륨과 릴리스 응답을 재현한 테스트 환경에서
검증합니다. CI는 Wings v1.12.3의 실제 파일 시스템 권한 설정 코드를 실행해 root 소유 볼륨에서 비루트 런타임으로 전환하는 과정도 확인합니다. 설치 스크립트는 UID/GID를 추측하거나 기존 데이터의 소유권을 바꾸지 않습니다. 호스팅 업체가 Wings의 부팅 시 권한 확인을 비활성화한 경우에는 업체의 권한 정책이 적용됩니다.
[Wings 설치 훅](https://github.com/pterodactyl/wings/blob/v1.12.3/server/install.go) · [Wings 시작 전 권한 설정](https://github.com/pterodactyl/wings/blob/v1.12.3/server/power.go)

별도로 빌드 증명을 확인할 수 있습니다.

```sh
gh attestation verify sculk-linux-x86_64 --repo kkaemok/Sculk \
  --signer-workflow kkaemok/Sculk/.github/workflows/distribution.yml --source-ref refs/heads/main
```

새 정식 버전은 `Cargo.toml`의 `workspace.package.version`을 올리고 개발
환경에서 `python3 scripts/release-metadata.py sync`로 내부 의존성과 잠금 파일을
동기화한 뒤 `main`에 반영합니다. 서버는 최신 정식 릴리스의 SemVer만 비교합니다.

CLI 작업이나 Ubuntu/systemd 배포에는 기존 명령을 계속 사용합니다. 호스팅의 연동 콘솔에 실제 TTY가 필요하다는 가정 없이 웹에서 관리자와 계정 승인을 진행할 수 있습니다. [Ubuntu 배포](../../docs/ubuntu.md)

Android Tablet + Direct TCP에서는 **인증된 서버의 동적 주소 사용**을 선택하면 고정 엔드포인트에 `booking-loco.kakao.com:443`만 입력하면 됩니다. CHECKIN 및 채팅 서버 주소는 인증 과정에서 확보되며 공개키 및 TLS 검증은 유지됩니다. 별도 신뢰한 RSA 공개키와 지문은 계속 필요합니다.

최초 로그인에서는 고급 설정을 열지 않고 이메일과 비밀번호를 입력한 뒤, 공개 소스의 고정 RSA 키를 사용하는 기본 프로필에 별도 동의할 수 있습니다. 현재 키의 실서버 유효성은 미검증입니다. 계정 및 채팅방 검증 후 읽기 전용 봇은 바로 시작할 수 있습니다. 연속 전송은 최초 호환성 테스트, 소유자 검증 기록, 호스트 정책 및 실행별 전송 승인 필요 조건을 유지합니다.

## 계정 인증 상태 확인

웹 **계정** 또는 호스팅 콘솔에서 `sculk account status`와
`sculk account recovery status`를 확인하세요. 현재 제공자 응답과 과거 기록을
별도로 표시하며, 일반 실패 후에는 Sculk 대기 시간 없이 수동으로 다시 시도할
수 있습니다. HTTPS 코드 12는 기존 공개 자료의 비밀번호 불일치 코드입니다.
그 코드만으로 등록 기기 한도나 계정 정지를 판단할 수 없습니다.

기기 등록은 먼저 패널에서 90초 안에 코드 요청에 동의한 뒤, 별도로 표시되는
시간 안에 공식 카카오톡 앱에서 코드를 확인하는 절차입니다. 다른 기기의
로그아웃을 요청받으면 공식 앱에서 등록 기기를 확인하세요. 새 설치 후 기존
기기 ID를 읽지 못한다면 이전 볼륨이나 확인된 백업에서 원래 기기와 계정
설정을 복원하세요.

명시적인 제공자 제한이나 세션 취소가 남아 있으면 먼저 공식 앱에서 문제를
해결하세요. 그 뒤 **계정**의 복구 확인 항목을 선택하고 기존 기기로 수동
인증을 한 번 승인하세요. LOGINLIST에서 계정 확인이 끝나면 제한이 감사 기록으로
이동합니다. 실패하거나 취소하면 제한 기록이 유지됩니다. 복구 파일을 삭제할
필요가 없습니다.

봇 중지와 스크립트 다시 로드는 정상 계정 세션을 유지합니다. 자동 재연결은
한 번 승인한 세션당 최대 다섯 번입니다. 서버를 다시 시작하면 계정 인증을
다시 승인해야 합니다. 기존 기기 파일, 복구 기록 두 개, 데이터베이스와 방
체크포인트를 함께 백업하세요. [복구 절차](../../docs/recovery.md)


### 스크립트·전송 오류 확인

웹 패널의 **개요** 또는 **계정**에서 최근 호출 실패와 전송 결과를 확인할
수 있습니다. 호스팅 콘솔의 `script/invocation-failed` 로그에는 스크립트
파일명, 줄, 열, 핸들러, 오류 유형과 제한 시간이 표시됩니다. 닉네임 조회나
스크립트 호출이 실패해도 다음 메시지는 계속 처리합니다. `live/outbound`에
전송 결과가 불명확하다고 표시되면 공식 앱에서 실제 상태를 확인하세요.
Sculk은 해당 요청을 자동으로 재전송하지 않습니다.
[스크립트 문서](../../docs/scripting.md) · [체크포인트 복구](../../docs/recovery.md)

별도 HTTP 애드온은 파일 관리자에서 `addons/<이름>.toml`을 추가하고,
`sculk.toml`의 `[http.addons]`에서 사용할 HTTPS 프로필을 지정하면 됩니다.
API 키 값은 호스트 환경에서 관리하고 설정에는 환경 변수 이름만 적으세요.
[HTTP 애드온 설정](../../docs/addons.md#separately-installed-http-addons)
