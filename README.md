Colab Server 사용 가이드
2026년 12월 22일 · @7109jun
개요
Colab Server(`cs`)는 Colab이나 Kaggle 런타임 안에서 작은 서버를 띄우고, 내 PC에서 그 런타임의 파일을 관리하게 해주는 Rust 도구예요. 파일 만들기·수정·삭제, 폴더 업로드/다운로드, 인터넷 파일 다운로드, Google Drive 접근, 폴더 동기화, 로그 따라보기, 작업물 통째로 저장하고 이어서 하기를 지원해요.
런타임을 새로 켜면 주소가 바뀌는데, 한 번만 설정해 두면 내 PC가 새 주소를 알아서 찾아 다시 연결해요. 마우스와 키보드로 쓰는 데스크톱 앱 `cs-desktop`도 있어요.
구성 요소
구성 요소	어디서 실행	하는 일
`cs serve`	Colab/Kaggle 런타임 (Linux)	서버. 파일 API, URL 다운로드 작업, 터널 관리
`cs` 명령들 (`ls`, `put`, `get` 등)	내 PC (Linux, Windows)	명령줄 클라이언트
`cs-desktop`	내 PC (Linux, Windows)	파일 탐색기·메모장·휴지통 등이 있는 데스크톱 앱
cloudflared	런타임	런타임의 서버를 인터넷 주소로 열어주는 터널. 없으면 자동으로 받아요
비공개 GitHub Gist	GitHub	런타임이 새 터널 주소를 적어두는 곳. 내 PC가 여기서 읽어요
`cs`와 `cs serve`는 같은 바이너리 하나예요. `cs-desktop`만 별도 바이너리예요.
동작 순서
노트북 셀을 실행하면 런타임에서 `cs serve`가 시작되고 cloudflared 터널 주소(`https://….trycloudflare.com`)가 생겨요.
서버가 그 주소를 내 비공개 Gist에 기록해요. 접속 토큰은 기록하지 않아요.
내 PC의 `cs`나 `cs-desktop`이 Gist에서 현재 주소를 읽고, 미리 정해 둔 고정 토큰으로 접속해요.
런타임이 재시작되면 2~3이 반복돼서, 내 PC는 설정을 바꾸지 않고도 다시 연결돼요.
지원 범위
	Linux	Windows
클라이언트 (`cs ls`, `cs put` 등)	지원	지원
데스크톱 앱 (`cs-desktop`)	지원	지원
서버 (`cs serve`)	지원 (Colab, Kaggle)	미지원
서버는 Colab/Kaggle의 Linux에서만 돌아요. Windows는 내 PC 쪽(클라이언트와 데스크톱 앱)만 공식 지원해요.
설치
내 PC에는 `cs`(명령줄)와 `cs-desktop`(데스크톱 앱)을, 런타임에는 `cs`(서버)를 설치해요. 가장 쉬운 방법은 GitHub 릴리스에서 받는 거예요.
릴리스 파일
저장소(`7109jun/CBJN`)에 `v0.1.0`처럼 `v`로 시작하는 태그를 푸시하면 CI가 아래 4개 파일을 릴리스에 올려요. 태그를 푸시하기 전에는 릴리스 파일이 없고, CI 실행 화면의 Artifacts에서도 받을 수 있어요.
파일	어디에 쓰나
`cs-linux-x86_64`	Colab/Kaggle 런타임(서버)과 Linux PC(클라이언트)
`cs-windows-x86_64.exe`	Windows PC(클라이언트)
`cs-desktop-linux-x86_64`	Linux PC(데스크톱 앱)
`cs-desktop-windows-x86_64.exe`	Windows PC(데스크톱 앱)
`cs-linux-x86_64`는 Colab과 같은 Ubuntu 22.04(glibc 2.35)에서 빌드해요. 최신 배포판에서 직접 빌드한 파일은 Colab에서 `GLIBC_2.xx not found`로 실행되지 않을 수 있어요.
내 PC에 설치하기
Linux
```bash
curl -L -o ~/.local/bin/cs https://github.com/7109jun/CBJN/releases/latest/download/cs-linux-x86_64
curl -L -o ~/.local/bin/cs-desktop https://github.com/7109jun/CBJN/releases/latest/download/cs-desktop-linux-x86_64
chmod +x ~/.local/bin/cs ~/.local/bin/cs-desktop
cs --version
```
`~/.local/bin`이 `PATH`에 없으면 추가하세요.
Windows (PowerShell)
```powershell
New-Item -ItemType Directory -Force $HOME\bin | Out-Null
Invoke-WebRequest https://github.com/7109jun/CBJN/releases/latest/download/cs-windows-x86_64.exe -OutFile $HOME\bin\cs.exe
Invoke-WebRequest https://github.com/7109jun/CBJN/releases/latest/download/cs-desktop-windows-x86_64.exe -OutFile $HOME\bin\cs-desktop.exe
& $HOME\bin\cs.exe --version
```
`%USERPROFILE%\bin`을 `PATH`에 추가하면 어느 폴더에서든 `cs`를 실행할 수 있어요. 서명되지 않은 파일이라 Windows SmartScreen 경고가 뜰 수 있어요.
직접 빌드하기
Rust(2024 edition을 지원하는 최신 stable)가 필요해요.
```bash
git clone https://github.com/7109jun/CBJN
cd CBJN/colab-server-src/colab-server

cargo build --release --locked                                  # cs (Windows는 cs.exe)
cargo build --release --locked --features desktop --bin cs-desktop   # 데스크톱 앱
```
결과물은 `target/release/`에 생겨요. 데스크톱 앱은 `desktop` 기능을 켜야 빌드돼요. 서버(`cs serve`)는 Linux에서만 빌드돼요.
런타임에는 어떻게 들어가나
제공된 노트북(`colab/cs-server.ipynb`, `colab/cs-server-kaggle.ipynb`)이 릴리스에서 `cs-linux-x86_64`를 받아 `/tmp/cs`로 저장하고 실행해요. 노트북 안의 `REPO = "7109jun/CBJN"` 값이 릴리스를 올린 저장소와 같은지 확인하세요.
처음 설정 (자동 재연결)
내 PC에서 `cs setup`을 한 번만 실행하고, 출력된 비밀값 3개를 노트북에 등록하면 끝이에요. 이후에는 런타임을 몇 번 다시 켜도 설정을 바꾸지 않아도 돼요.
1단계. GitHub 토큰 만들기
서버가 새 터널 주소를 적을 비공개 Gist를 만들고 쓰기 위해 `gist` 권한이 있는 토큰이 필요해요.
GitHub → Settings → Developer settings → Personal access tokens → Tokens (classic) → Generate new token (classic)
이름은 아무거나(예: `colab-server`), 권한은 `gist` 하나만 체크해요.
만들어진 `ghp_...` 토큰을 복사해 두세요. 다시 볼 수 없어요.
코드는 이 토큰으로 Gist API만 호출해요. 다른 저장소나 계정 권한은 쓰지 않지만, 필요 이상의 권한을 주지 마세요. Fine-grained 토큰은 테스트하지 못했어요.
2단계. `cs setup` 실행
```bash
cs setup --github-token ghp_xxxxxxxxxxxxxxxx
```
비공개 Gist를 만들고, 무작위 고정 접속 토큰을 생성해서 이런 출력을 보여줘요.
```text
automatic reconnect is set up (secret gist <gist id>).

Add these three secrets to your notebook runtime, then run the notebook cell:
  Colab : the key icon in the left sidebar -> Secrets (enable 'Notebook access')
  Kaggle: Add-ons -> Secrets

  CS_TOKEN         <고정 접속 토큰>
  CS_GITHUB_TOKEN  (the GitHub token you just used)
  CS_GIST_ID       <gist id>
```
설정은 PC에 저장돼요. Linux는 `~/.config/cs/profile.json`, Windows는 `%APPDATA%\cs\profile.json`이고, Linux에서는 내 계정만 읽을 수 있도록(0600) 만들어요. 이 파일에 GitHub 토큰과 접속 토큰이 들어 있으니 남에게 보내지 마세요.
옵션	의미
`--github-token T`	(필수) `gist` 권한이 있는 GitHub 토큰. `CS_GITHUB_TOKEN` 환경변수로도 줄 수 있어요
`--token T`	고정 접속 토큰을 직접 정해요. 안 주면 무작위로 만들어요
`--gist-id ID`	새로 만들지 않고 기존 Gist를 재사용해요
다른 PC를 같은 서버에 연결하려면 같은 값으로 `cs setup --github-token … --gist-id <id> --token <접속 토큰>`을 실행하세요.
3단계. 노트북에 비밀값 등록
이름	값
`CS_TOKEN`	`cs setup`이 출력한 고정 접속 토큰
`CS_GITHUB_TOKEN`	1단계에서 만든 `ghp_...` 토큰
`CS_GIST_ID`	`cs setup`이 출력한 Gist id
Colab: 왼쪽 사이드바의 키(🔑) 아이콘 → 보안 비밀에 세 개를 추가하고 각각 노트북 액세스를 켭니다.
Kaggle: 노트북 메뉴 Add-ons → Secrets에 세 개를 추가하고 이 노트북에 연결(attach)합니다.
비밀값을 안 넣으면 서버는 매 실행마다 무작위 토큰을 쓰고 자동 재연결이 꺼져요. 이 경우는 다음 섹션의 수동 연결 모드로 쓰면 돼요.
Colab에서 실행하기
노트북은 저장소의 `colab/cs-server.ipynb`예요. Colab에서 파일 → 노트북 업로드 또는 GitHub 탭으로 열어요. 런타임은 CPU면 충분해요.
셀 구성
순서	셀	하는 일
1	Drive 마운트 (선택)	`/content/drive`에 내 Drive를 붙여요. 필요 없으면 건너뛰어도 돼요
2	비밀값 읽기	`google.colab.userdata`에서 `CS_TOKEN`, `CS_GITHUB_TOKEN`, `CS_GIST_ID`를 읽어요. 없으면 무작위 토큰 모드로 가요
3	설치와 실행	릴리스에서 `cs-linux-x86_64`를 `/tmp/cs`로 받고 `cs serve`를 시작해요
실행 순서
처음 설정에서 만든 비밀값 3개를 등록하고 노트북 액세스를 켜요.
(Drive를 쓸 때) 1번 셀을 실행하고 권한 창에서 허용해요.
2·3번 셀을 실행해요. 3번 셀은 계속 실행 상태로 남는 게 정상이에요. 멈추면 서버도 꺼져요.
출력에 `ENDPOINT https://….trycloudflare.com` 줄이 나오면 준비 끝이에요. 노트북은 이 주소를 Gist에 `running` 상태로 올려요.
내 PC에서 바로 `cs ls`, `cs-desktop`을 써요. 주소를 따로 입력할 필요가 없어요.
출력 줄의 의미
출력	의미
`ENDPOINT <url>`	고정 토큰 모드예요. 토큰은 출력하지 않아요. 클라이언트가 Gist에서 이 주소를 자동으로 읽어요
`CONNECT cs connect <url> --token <t>`	무작위 토큰 모드예요. 이 명령을 PC에 그대로 붙여 넣어야 해요 (수동 연결 모드 참고)
Drive 쓰는 법
Drive는 `/drive/MyDrive/...` 경로로 보여요. 예를 들어 `cs ls /drive/MyDrive`로 목록을 보고, `cs put data.zip /drive/MyDrive/data/`로 올려요. Colab 로컬 디스크(`/content`)에서 Drive로 옮기는 `cs mv`는 파일시스템이 달라서 서버가 복사 후 삭제로 처리해요.
Drive는 쓰기가 늦게 반영될 수 있어요. 런타임을 끝내기 전에는 노트북에서 `drive.flush_and_unmount()`를 실행해서 쓰기를 마무리하세요.
런타임이 끊긴 뒤
무료 Colab은 일정 시간 후 또는 브라우저를 닫으면 런타임이 끊겨요. 이 경우 노트북 셀을 다시 실행하기만 하면 새 터널 주소가 Gist에 올라가고 클라이언트가 자동으로 따라가요. 서버가 정상 종료되면 Gist 상태가 `stopped`로 바뀌어서 클라이언트가 "서버가 꺼졌다"고 바로 알려줘요. 갑자기 끊긴 경우에는 `updated` 시각이 오래된 걸 보고 알려줘요.
> Colab의 시작 자체(노트북 열기, 셀 실행)는 자동화하지 않아요. 이용약관 때문에 일부러 넣지 않았어요.
Kaggle에서 실행하기
노트북은 `colab/cs-server-kaggle.ipynb`예요. 구조는 Colab과 같고, 비밀값을 `kaggle_secrets`에서 읽는 것과 기본 루트가 다릅니다.
준비
Kaggle 계정을 전화번호로 인증하세요. 인증하지 않으면 노트북에서 Internet를 켜지 못해요.
새 노트북에 `cs-server-kaggle.ipynb`를 Import해요.
오른쪽 설정 패널에서 Internet를 On으로 해요. 꺼져 있으면 우리 바이너리를 내려받지도, 터널을 열지도 못해요.
Add-ons → Secrets에 `CS_TOKEN`, `CS_GITHUB_TOKEN`, `CS_GIST_ID`를 추가하고 이 노트북에 연결해요.
실행
셀을 위에서부터 실행하면 돼요. 서버 셀이 계속 실행 중이고 `ENDPOINT https://….trycloudflare.com`이 출력되면 준비 끝이에요.
Colab과 다른 점
항목	Colab	Kaggle
기본 루트	`/content`	`/kaggle/working`
비밀값	사이드바 키 아이콘, `google.colab.userdata`	Add-ons → Secrets, `kaggle_secrets`
Drive	`/drive/MyDrive`로 마운트 가능	없음
인터넷	기본 켜짐	수동으로 On, 전화 인증 필요
영구 저장	런타임 종료 시 로컬 디스크는 사라짐	`/kaggle/working`은 노트북 버전 저장 때만 출력으로 남음
두 플랫폼 모두 런타임이 사라지기 전에 `cs save`로 작업 폴더를 내 PC에 받아 두는 것이 가장 안전해요 (작업 흐름 예시 참고). `--platform auto`가 플랫폼을 자동으로 고르고, 직접 정하려면 `--platform colab|kaggle|generic`을 써요.
수동 연결 모드
자동 재연결을 설정하지 않았거나 일회용으로만 쓸 때에는 서버가 출력하는 연결 명령을 그대로 쓰면 돼요.
```bash
cs connect https://xxxx.trycloudflare.com --token <토큰>
```
`cs connect`는 주소와 토큰을 PC 설정 파일에 저장해요. 이후 다른 명령은 인자 없이 그 서버로 가요.
수동 연결을 하면 자동 재연결(Gist 조회)이 꺼져요. 다시 켜려면 `cs setup`을 다시 실행하세요.
터널 주소는 런타임을 다시 시작할 때마다 바뀝니다. 그때마다 새 `cs connect` 명령을 실행해야 해요.
환경변수로 연결
설정 파일을 건드리지 않고 한 번만 다른 서버에 연결하고 싶을 때 써요. 이 값들이 설정 파일보다 우선해요.
```bash
# Linux / macOS
CS_URL=https://xxxx.trycloudflare.com CS_TOKEN=<토큰> cs ls

# Windows PowerShell
$env:CS_URL="https://xxxx.trycloudflare.com"; $env:CS_TOKEN="<토큰>"; cs ls
```
현재 연결 확인
`cs info`는 현재 연결된 서버의 플랫폼, 루트, 버전, 디스크 여유 공간을 보여줘요. 연결이 안 되면 원인이 함께 나와요.
노트북을 공유할 때
무작위 토큰 모드에서는 셀 출력에 토큰이 그대로 남아요. 노트북을 다른 사람에게 보내기 전에는 반드시 출력을 지우고(Colab: 편집 → 모든 출력 지우기) 보내세요. 고정 토큰 모드는 출력에 토큰이 나오지 않지만, 터널 주소는 남아 있으니 같이 지우는 편이 좋아요.
CLI 명령 레퍼런스
경로 규칙
서버 쪽 경로는 항상 `/`로 시작하는 가상 경로예요. `/`는 서버 루트(Colab `/content`, Kaggle `/kaggle/working`)를 뜻해요.
Drive는 `/drive/MyDrive/...`으로 보여요.
루트 밖으로 나가는 `..`는 거부되고, 심볼링크는 따라가지 않아요.
로컬 경로는 평소처럼 써요.
서버 실행: `cs serve`
보통은 노트북이 실행해요. 직접 쓸 일은 거의 없지만 옵션은 이렇습니다.
옵션	환경변수	기본값	설명
`--root`	`CS_ROOT`	Colab `/content`, Kaggle `/kaggle/working`	서버가 다루는 최상위 폴더
`--port`	`CS_PORT`	`8765`	리슨 포트
`--bind`		`127.0.0.1`	리슨 주소. 터널을 쓰면 그대로 두세요
`--token`	`CS_TOKEN`	무작위	접속 토큰
`--tunnel`		`cloudflared`	`cloudflared` 또는 `none`
`--cloudflared`	`CS_CLOUDFLARED`	자동	cloudflared 실행 파일 경로. 없으면 `~/.cache/cs`에 자동으로 받아요
`--platform`		`auto`	`auto`, `colab`, `kaggle`, `generic`
`--publish`		`auto`	`auto`, `gist`, `none`. Gist에 주소를 게시할지
`--gist-id`	`CS_GIST_ID`		게시할 Gist
`--github-token`	`CS_GITHUB_TOKEN`		Gist 쓰기용 토큰
연결·정보
명령	설명
`cs setup --github-token T [--token T] [--gist-id ID]`	자동 재연결 설정. 자세한 내용은 "처음 설정" 참고
`cs connect <url> --token T`	수동 연결
`cs info`	서버 버전·플랫폼·디스크·Drive 상태와 자동 재연결 상태
파일 다루기
명령	설명
`cs ls [-l] [PATH]`	목록. `-l`은 크기와 수정 시각까지
`cs cat <PATH>`	파일 내용을 화면에 출력
`cs write <PATH> [--text T]`	파일 만들기/덮어쓰기. `--text`가 없으면 표준 입력을 써요
`cs edit <PATH>`	`$VISUAL` 또는 `$EDITOR`에 지정한 내 편집기로 열어 수정하고, 저장하면 서버에 반영
`cs mkdir <PATH>`	폴더 생성
`cs cp <FROM> <TO> [-f]`	복사. `-f`는 덮어쓰기
`cs mv <FROM> <TO> [-f]`	이동/이름 변경
`cs rm [-r] <PATH>`	삭제. 폴더는 `-r`이 필요해요. 되돌릴 수 없어요 (휴지통은 데스크톱 앱에서만 제공)
전송
명령	설명
`cs put <LOCAL> [REMOTE] [-f] [-n]`	업로드. 폴더도 가능. 중단되면 같은 명령을 다시 실행하면 이어서 올려요
`cs get <REMOTE> [LOCAL] [-f] [--archive]`	다운로드. 폴더는 tar.gz로 스트리밍해서 풀어 주고, `--archive`는 풀지 않고 아카이브 그대로 저장
`cs dl <URL> [DEST] [옵션]`	서버가 인터넷에서 파일을 받아요 (아래 참고)
업로드는 32 MiB 조각으로 나눠서 보내요. 터널(Cloudflare)의 요청 크기 제한을 피하고, 끊겨도 이어서 올리기 위한 것이에요. 진행 중에는 `<이름>.cs-part` 임시 파일이 서버에 생기고 완료되면 이름이 바뀝니다. 다운로드는 Range 요청으로 이어받기를 지원해요.
`cs dl` 옵션
옵션	설명
`--sha256 HEX`	다 받은 뒤 해시를 검사해요
`-x`, `--extract`	다 받은 뒤 풀어요 (zip, tar, tar.gz만)
`-c`, `--connections N`	동시 연결 수. 기본 8, 최대 16
`-H`, `--header "K: V"`	요청 헤더 추가. 여러 번 쓸 수 있어요 (토큰이 필요한 다운로드용)
`-f`, `--force`	이미 있는 파일을 덮어써요
`-d`, `--detach`	진행을 기다리지 않고 작업만 등록하고 끝내요
`DEST` 끝에 `/`를 붙이면 "이 폴더 안에 서버가 정해 준 파일 이름으로 저장"이라는 뜻이에요. 서버가 Range를 지원하면 여러 연결로 나눠 받고, 아니면 하나로 받아요.
작업(Jobs)
오래 걸리는 `cs dl`은 서버에 작업으로 등록돼요. 작업은 내 PC 명령이 끝나도 서버에서 계속 진행해요.
명령	설명
`cs jobs [id]`	작업 목록 또는 한 개의 상세
`cs wait <id>`	진행률을 보며 끝날 때까지 기다림
`cs cancel <id>`	작업 취소
동기화: `cs sync`
```bash
cs sync <local> <remote> [--pull] [--delete] [-n] [-f] [--exclude GLOB]
```
기본은 내 PC → 서버 방향(push)이고, `--pull`이면 서버 → 내 PC예요.
파일이 바뀌었는지는 크기와 수정 시각으로 판단하고, 시각은 2초 오차를 허용해요. 내용 해시는 비교하지 않아요.
`--delete`: 반대편에만 있는 파일을 지워요. 처음에는 꼭 `-n`과 함께 써 보세요.
`-n`: 실제로 하지 않고 무엇을 할지 목록만 보여줘요(dry-run).
`--exclude GLOB`: 제외할 패턴. 여러 번 쓸 수 있어요. 예: `--exclude target --exclude '*.pyc'`
로그 보기: `cs tail`
```bash
cs tail -f -n 50 /content/train.log
```
`-n N`은 마지막 N줄을 보여줘요.
`-f`는 새로 추가되는 내용을 계속 보여줘요. `Ctrl+C`로 끝내세요.
로그가 다시 시작되어 파일이 줄어들면 이를 알아차리고 처음부터 다시 따라가요.
저장과 복원: `cs save` / `cs restore`
```bash
cs save /content/myproject -o myproject.tar.gz
cs restore myproject.tar.gz /content
```
명령	옵션	설명
`cs save <remote>`	`-o OUT`, `--format tar.gz` 또는 `--format zip`, `-f`	서버의 폴더/파일을 하나의 아카이브로 내 PC에 받아요. 기본 형식은 `tar.gz`
`cs restore <archive> [dest]`	`--keep`	아카이브를 새 런타임에 올려 이어서 작업할 수 있게 풀어요
`save`는 심볼링크를 저장하지 않아요.
`restore`는 아카이브를 먼저 서버의 `/.cs-restore/`에 올리고 거기서 풀어요. 풀기가 끝나면 올린 아카이브는 지워요. `--keep`이면 남겨 두어요.
데스크톱 앱 `cs-desktop`
마우스와 키보드로 쓰는 작은 데스크톱 환경이에요. 서버의 파일을 내 PC의 폴더처럼 다루는 앱 모음이고, 화면은 모두 내 PC에서 그려요. 서버에서 화면을 스트리밍하거나 원격 셸을 열지는 않아요. 밝은 테마로 만들었어요.
실행
다운로드한 `cs-desktop-windows-x86_64.exe` 또는 `cs-desktop-linux-x86_64`를 더블클릭(리눅스는 `chmod +x` 후 실행)하면 돼요. 연결 정보는 CLI와 같은 설정 파일을 써요. 즉 `cs setup`을 이미 했다면 바로 연결되고, 아니면 연결 정보를 입력하라고 안내해요. 서버가 꺼져 있으면 15초마다 다시 연결을 시도하고, 시작 중 바로 열 앱을 정할 수도 있어요.
```bash
cs-desktop --open explorer          # 탐색기를 바로 열기
cs-desktop --open notepad:/a.txt    # 메모장에서 /a.txt 열기
```
화면 아래는 작업 표시줄이고, 오른쪽에 연결 상태와 시계가 보여요. 창은 끌어서 옮기고, 최소화·최대화·닫기 버튼을 쓸 수 있어요. 한글이 깨지지 않도록 실행할 때 PC에 설치된 CJK 폰트를 찾아 써요. 폰트가 없으면 화면 글자가 영어로 표시돼요.
내장 앱
앱	하는 일
파일 탐색기	서버 폴더 탐색, 새 폴더·이름 변경·복사·이동, 다운로드(폴더는 tar.gz), 삭제(휴지통으로 이동). 수정 시각은 내 PC의 현지 시간으로 보여줘요
메모장	UTF-8 텍스트 파일 편집. `Ctrl+S`로 저장. 최대 5 MiB까지 열어요
휴지통	삭제한 항목을 복원하거나 영구 삭제
시계	현재 시각
날짜	달력
캡처 도구	화면 캡처 (아래 참고)
작업	서버의 URL 다운로드(`cs dl`)와 진행 상황
Firefox는 이번 버전에 넣지 않았어요.
파일 탐색기
내 PC의 파일을 탐색기 창에 끌어다 놓으면 현재 보고 있는 서버 폴더로 업로드돼요.
다운로드한 파일은 `~/Downloads`(Windows는 다운로드 폴더)에 저장돼요.
폴더는 더블클릭하면 들어가고, 파일은 더블클릭하면 메모장에서 열려요.
메모장의 충돌 처리
메모장은 파일을 열 때의 ETag를 기억해요. 저장할 때 서버의 파일이 그사이 다른 곳에서 바뀔 것이 확인되면 조용히 덮어쓰지 않고 충돌이라고 알려 줘요. 내 변경을 유지할지, 서버 버전을 다시 불러올지 직접 고를 수 있어요.
휴지통
서버에는 휴지통이 없어서 앱이 클라이언트 쪽에서 흐름을 만들어요. 삭제하면 항목이 서버의 `/.cs-trash/<id>/`로 옮겨지고 원래 위치 정보(`.meta.json`)가 함께 저장돼요. Drive 안의 항목은 다른 파일시스템으로 옮기면 복사가 될 수 있어 `/drive/MyDrive/.cs-trash`를 써요. 복원은 원래 위치로 되돌리고, 비우기는 영구 삭제예요. 런타임이 사라지면 휴지통(Drive 밖)도 같이 사라져요.
캡처 도구
지연 시간: 0, 3, 5, 10초 중 선택.
영역을 드래그해 잘라내거나 전체 화면을 캡처해요.
결과는 PNG로 저장(`~/Pictures/ColabServer`), 서버로 업로드, 클립보드 복사 중 선택.
이 도구는 이 앱 자신의 화면만 캡처해요. 내 PC 전체 화면이나 다른 프로그램은 찍지 않아요.
확인된 범위
Linux(가상 디스플레이)에서는 탐색기·메모장(한글)·달력·시계·캡처 도구·휴지통 화면을 직접 확인했고, 실제 서버와 통신하는 자동 테스트도 통과했어요. Windows에서 실제로 실행해 본 것은 아직 없고, CI에서 빌드가 통과한 것만 확인됐어요.
작업 흐름 예시
하루 시작하기
Colab 또는 Kaggle에서 노트북 셀을 실행해요. `ENDPOINT` 줄이 나오면 준비 끝이에요.
내 PC에서 `cs info`로 연결을 확인해요.
어제 저장해 둔 아카이브가 있으면 `cs restore`로 복원해요.
데이터셋 올리고 학습 로그 보기
```bash
# 큰 폴더를 올려요. 끊기면 같은 명령을 다시 실행하면 이어서 올라가요
cs put ./dataset /content/dataset

# 노트북에서 학습을 돌리는 동안 로그를 실시간으로 봐요
cs tail -f -n 100 /content/train.log
```
코드 동기화
```bash
# 변경된 파일만 올려요. 먼저 -n으로 무엇이 바뀌는지 보세요
cs sync ./src /content/src -n --exclude target --exclude '*.pyc'
cs sync ./src /content/src --exclude target --exclude '*.pyc'

# 학습 결과(체크포인트)를 내 PC로 다시 내려받기
cs sync ./results /content/results --pull
```
큰 파일을 서버가 직접 받게 하기
큰 모델이나 데이터는 내 PC를 거치지 않고 서버가 인터넷에서 직접 받는 편이 훨씬 빠르고 내 회선을 쓰지 않아요.
```bash
# 공개 주소: 기본 8개 연결로 받고, 해시를 검사해요
cs dl https://example.com/data.tar.gz /content/data/ --sha256 <hex> -x

# 토큰이 필요한 주소 (예: Hugging Face)
cs dl https://huggingface.co/<repo>/resolve/main/model.safetensors /content/models/ -H "Authorization: Bearer hf_xxx"

# 오래 걸리는 다운로드는 등록만 하고 나중에 확인해요
cs dl <URL> /content/big/ -d
cs jobs
cs wait 3
```
토큰이 들어 있는 `-H` 값은 쉘 기록에 남을 수 있어요. 모델 접속용 토큰은 읽기 전용으로 만드세요.
런타임이 끝나기 전에 저장하고, 새 런타임에서 이어서 하기
```bash
# 1) 종료 전에 작업 폴더를 하나의 파일로 받아 두어요
cs save /content/myproject -o myproject.tar.gz

# 2) 내일 새 런타임에서 노트북 셀을 실행한 뒤 복원해요
cs restore myproject.tar.gz /content
```
`cs save`는 심볼링크를 저장하지 않아요. 학습 환경(`pip install`한 패키지)은 아카이브에 들어 있지 않으니 `requirements.txt`를 함께 보관하세요.
버려지는 것을 줄이는 습관
학습 결과는 `/content`에만 두지 말고 `/drive/MyDrive/...`에도 저장해요 (Colab).
Drive를 쓰면 끝내기 전에 `drive.flush_and_unmount()`를 실행해요.
Kaggle은 `/kaggle/working`에 저장하고, 중요한 파일은 `cs save`로 받아 두세요.
