# Colab Server (`cs`)

Colab/Kaggle 런타임 안에서 작은 서버를 띄우고, **내 PC에서 파일을 관리**하게 해주는 Rust 도구예요.
파일 생성·수정·삭제, 폴더 다운로드/업로드, 인터넷 파일 다운로드(멀티 커넥션·이어받기), Google Drive 접근, 폴더 동기화(`sync`), 로그 따라보기(`tail -f`), 작업물 통째로 저장/이어하기(`save`/`restore`)를 지원해요.
런타임이 재시작돼도 새 주소를 **자동으로** 찾아 다시 연결하고, 마우스·키보드로 쓰는 **데스크톱 앱**(`cs-desktop`)도 있어요.

```
[내 PC: cs ... / cs-desktop]  ⇄  HTTPS  ⇄  [cloudflared 터널]  ⇄  [Colab/Kaggle: cs serve]
              └── 새 주소는 비공개 GitHub Gist로 전달 (자동 재연결) ──┘
```

하나의 바이너리 `cs`에 서버(`cs serve`)와 클라이언트 명령이 같이 들어 있어요. 데스크톱 앱은 별도 바이너리 `cs-desktop`이에요.

| | Linux | Windows |
|---|---|---|
| 클라이언트 (`cs ls`, `cs put` ...) | 지원 | 지원 |
| 데스크톱 앱 (`cs-desktop`) | 지원 | 지원 |
| 서버 (`cs serve`) | 지원 (Colab, Kaggle) | 미지원 |

## 설치

> Windows·Linux별 자세한 설치 방법(소스 빌드, PATH, 문제 해결)은 **[INSTALL.md](INSTALL.md)**에 있어요.

[릴리스](https://github.com/7109jun/CBJN/releases) 페이지(`v*` 태그를 푸시하면 CI가 만들어요)에서 내 OS에 맞는 파일을 받아요.

| 파일 | 용도 |
|---|---|
| `cs-linux-x86_64` | 서버(Colab/Kaggle에서 사용)와 Linux 클라이언트 |
| `cs-windows-x86_64.exe` | Windows 클라이언트 |
| `cs-desktop-linux-x86_64`, `cs-desktop-windows-x86_64.exe` | 데스크톱 앱 |

- **Linux**: `chmod +x cs-linux-x86_64 && sudo mv cs-linux-x86_64 /usr/local/bin/cs`
- **Windows**: `cs-windows-x86_64.exe`를 `cs.exe`로 이름을 바꿔 PATH에 있는 폴더에 두거나, 그 폴더를 PATH에 추가해요. 처음 실행할 때 SmartScreen 경고가 뜰 수 있어요(서명되지 않은 바이너리라서요).
- 노트북은 `cs-linux-x86_64`를 릴리스에서 자동으로 받아 `/tmp/cs`로 써요. 따로 설치할 필요가 없어요.
- 직접 빌드하려면 아래 [빌드·테스트](#빌드테스트)를 보세요.

## 빠른 시작

### A. 자동 재연결 (권장)

런타임을 새로 켤 때마다 주소가 바뀌어요. 한 번만 설정해 두면 PC가 새 주소를 알아서 찾아요.

**1. 내 PC에서 한 번만** — GitHub에서 `gist` 권한만 있는 토큰을 만들고:

```
cs setup --github-token ghp_xxx
```

비공개 Gist와 고정 접속 토큰을 만들고, 노트북에 넣을 비밀 3개(`CS_TOKEN`, `CS_GITHUB_TOKEN`, `CS_GIST_ID`)를 알려줘요.

**2. 노트북에 비밀 등록** — Colab은 왼쪽 🔑 *보안 비밀*, Kaggle은 *Add-ons → Secrets*에 위 3개를 넣어요.

**3. 노트북 실행** — Colab은 `colab/cs-server.ipynb`, Kaggle은 `colab/cs-server-kaggle.ipynb`. 서버가 주소를 Gist에 올리고 `ENDPOINT ...` 줄을 출력해요. 토큰은 출력되지 않아요.

**4. 이후 내 PC에서는 그냥 쓰기** — `cs ls /`, `cs-desktop` 모두 Gist에서 현재 주소를 읽어요. 서버가 정상 종료되면 Gist에 `stopped`로 기록돼서 "서버가 꺼졌어요. 노트북을 다시 실행하세요"라고 알려줘요.

> **노트북 *시작* 자체는 자동화할 수 없어요.** Colab은 브라우저에서 셀을 실행해야 하고 외부에서 런타임을 켜는 공식 방법이 없어요. 자동화되는 건 "켜진 뒤 PC가 새 주소를 찾는 것"이에요.

### 플랫폼별 차이

| | Colab | Kaggle |
|---|---|---|
| 노트북 | `colab/cs-server.ipynb` | `colab/cs-server-kaggle.ipynb` |
| 기본 루트 | `/content` | `/kaggle/working` |
| 비밀 등록 | 🔑 보안 비밀 (*노트북 액세스* 켜기) | Add-ons → Secrets (노트북에 연결) |
| 인터넷 | 기본 켜짐 | **직접 켜야 함**(Session options → Internet, 전화번호 인증 필요) |
| Drive | `/drive/MyDrive`로 사용 | 없음 |

셀은 위에서부터 실행하고, 서버 셀은 **계속 실행 상태로 둬야** 해요(멈추면 서버도 꺼져요). 출력에 `ENDPOINT ...`가 보이면 준비 끝이에요. 비밀을 넣지 않으면 무작위 토큰 모드가 되어 `CONNECT cs connect ...` 줄이 나와요.

### B. 수동 연결 (비밀 없이)

노트북을 실행하면 이런 줄이 출력돼요. 내 PC에서 한 번 실행하세요 (런타임이 바뀔 때마다 다시 해야 해요).

```
cs connect https://quiet-river-1234.trycloudflare.com --token 3f9a...
```

### 사용

```
cs info                                   # 디스크, Drive 마운트 상태
cs ls -l /                                # 목록
cs put ./dataset /data                    # 업로드 (폴더 가능, 이어올리기)
cs get /outputs ./outputs                 # 폴더 다운로드 (tar.gz로 스트리밍해 바로 풀어줘요)
cs dl https://example.com/model.zip /models/ -x      # 런타임이 직접 다운로드 + 압축 해제
cs cp /outputs /drive/MyDrive/backup      # 서버 안에서 복사 (진행률 표시)
cs edit /train.py                         # 로컬 $EDITOR로 수정 후 저장
cs sync ./project /project --exclude .git/   # 바뀐 파일만 올리기 (--pull: 반대로)
cs tail -f /logs/train.log                # 학습 로그 따라보기
cs save /project                          # 폴더 통째로 내 PC에 tar.gz로 저장
cs restore project-20261222-0530.tar.gz   # 새 런타임에 올리고 풀어서 이어서 작업
```

경로는 서버 루트(기본 `/content`) 기준이에요. Drive는 `/drive/MyDrive/...`로 접근해요.

## 작업 흐름 예시

**하루 시작**: 노트북 서버 셀 실행 → `cs info`로 연결 확인 → 어제 저장한 게 있으면 `cs restore`.

**데이터 올리고 학습 로그 보기**
```
cs put ./dataset /content/dataset          # 끊기면 같은 명령을 다시 실행하면 이어서 올려요
cs tail -f -n 100 /content/train.log       # Ctrl+C로 종료
```

**코드 동기화** — 먼저 `-n`으로 무엇이 바뀌는지 확인해요.
```
cs sync ./src /content/src -n --exclude target --exclude '*.pyc'
cs sync ./src /content/src --exclude target --exclude '*.pyc'
cs sync ./results /content/results --pull   # 결과를 내 PC로
```

**큰 파일은 서버가 직접 받기** (내 회선을 쓰지 않아요)
```
cs dl https://example.com/data.tar.gz /content/data/ --sha256 <hex> -x
cs dl https://huggingface.co/<repo>/resolve/main/model.safetensors /content/models/ -H "Authorization: Bearer hf_xxx"
cs dl <URL> /content/big/ -d && cs jobs && cs wait 3    # 등록만 하고 나중에 확인
```
`-H`에 토큰을 쓰면 셸 기록에 남을 수 있으니 읽기 전용 토큰을 쓰세요.

**런타임이 끝나기 전에 저장하고, 새 런타임에서 이어하기**
```
cs save /content/myproject -o myproject.tar.gz
cs restore myproject.tar.gz /content          # 새 런타임에서
```
`pip install`한 패키지는 아카이브에 없으니 `requirements.txt`를 같이 보관하세요. Colab은 `/drive/MyDrive`에도 결과를 두고, 끝내기 전에 `drive.flush_and_unmount()`를 실행하세요.

## 명령어

| 명령 | 설명 |
|---|---|
| `connect <url> --token T` | 접속 정보 저장 (`CS_URL`/`CS_TOKEN` 환경변수가 우선) |
| `info` | 서버/디스크/Drive 상태 |
| `ls [-l] [path]` | 목록 |
| `cat <path>` | 파일 내용 출력 (바이너리도 그대로) |
| `edit <path>` | 내려받아 `$VISUAL`/`$EDITOR`로 편집 후 저장. 그 사이 원격이 바뀌었으면 덮어쓰지 않아요 |
| `write <path> [--text T]` | 텍스트 쓰기 (없으면 stdin) |
| `put <local> [remote] [-f] [-n]` | 업로드. 32 MiB 청크, 끊기면 서버의 `.cs-part`에서 이어받음. `-f` 덮어쓰기, `-n` 있으면 건너뛰기 |
| `get <remote> [local] [-f] [--archive]` | 다운로드. 파일은 이어받기, 폴더는 스트리밍 후 로컬에서 풀기 |
| `mkdir`, `rm [-r]`, `mv [-f]`, `cp [-f]` | 서버 쪽 파일 조작. `cp`/`mv`는 기존 폴더 대상이면 그 안으로 들어가요(유닉스와 동일) |
| `dl <url> [dest] [-x] [-c N] [--sha256 H] [-H 'K: V'] [-f] [-d]` | 서버가 URL을 받아 저장. 리다이렉트·`Content-Disposition` 이름·헤더(예: Hugging Face 토큰) 지원 |
| `setup --github-token T` | 자동 재연결 설정(비공개 Gist + 고정 토큰). 노트북에 넣을 비밀 3개를 출력 |
| `sync <local> <remote> [--pull] [--delete] [-n] [-f] [--exclude G]` | 크기+수정시간이 다른 파일만 전송. `--delete`는 도착지에만 있는 파일 삭제, `-n`은 미리보기 |
| `tail [-f] [-n N] <path>` | 파일 끝부분 / 계속 따라보기 (잘려 나가면 처음부터 다시) |
| `save <remote> [-o out] [--format tar.gz\|zip] [-f]` | 폴더/파일을 로컬 아카이브로 저장. 심볼릭 링크는 담지 않아요 |
| `restore <archive> [dest] [--keep]` | 저장한 아카이브를 서버에 올리고 풀기 (`save`의 짝) |
| `jobs [id]`, `wait <id>`, `cancel <id>` | 백그라운드 작업(dl, cp, Drive로 이동) 관리. 클라이언트를 닫아도 서버에서 계속 돌아요 |

## 데스크톱 앱 (`cs-desktop`)

서버를 "컴퓨터처럼" 쓰는 창 모양 앱이에요(밝은 테마). 마우스와 키보드로 조작해요.

| 앱 | 하는 일 |
|---|---|
| Firefox | **내 PC의 Firefox**로 웹 페이지를 열고, 서버 파일을 임시 폴더로 받아 미리 봐요(탐색기 우클릭 → *Firefox로 열기*). Firefox가 없으면 기본 브라우저를 써요 |
| 파일 탐색기 | 이동·뒤로/앞으로, 새 폴더/파일, 이름 바꾸기, 복사·잘라내기·붙여넣기, 다중 선택, 우클릭 메뉴, 파일 끌어다 놓기로 업로드, 폴더를 `.tar.gz`/`.zip`으로 저장, 압축 풀기 |
| 메모장 | 서버의 텍스트 파일 편집(`Ctrl+S`). 그 사이 다른 곳에서 바뀌었으면 덮어쓰지 않고 알려줘요 |
| 휴지통 | 삭제는 휴지통으로 이동(복원 가능). 비우기·완전 삭제. Drive 파일은 Drive의 휴지통으로 가서 큰 복사가 없어요 |
| 시계 / 날짜 | 아날로그+디지털 시계, 달력(오늘·D-day) |
| 캡처 도구 | 앱 화면 캡처(지연 0/3/5/10초, 드래그로 영역 자르기), PNG 저장·서버에 저장·클립보드 복사 |
| 작업 | URL 다운로드 시작, 서버 작업(다운로드·압축 해제·이동) 진행률과 취소 |

```
cs-desktop                    # 저장된 서버(또는 CS_URL/CS_TOKEN)로 연결
cs-desktop --open notepad:/train.py --open jobs
```

연결이 끊기면 작업표시줄에 *연결 끊김*이 뜨고, 15초마다 Gist에서 새 주소를 찾아 다시 연결해요. 한글 표시는 시스템 CJK 글꼴(맑은 고딕, Noto Sans CJK 등)을 쓰고, 없으면 영어로 표시돼요. 다운로드는 `~/Downloads`, 캡처는 `~/Pictures/ColabServer`에 저장돼요.

> Firefox 앱은 서버에서 브라우저를 돌려 화면을 스트리밍하지 않아요. 무료 Colab 약관이 원격 데스크톱 방식을 제한하기 때문에, 페이지는 항상 내 PC의 브라우저에서 열려요. 서버의 HTML은 파일 하나로 열리므로 상대 경로로 불러오는 이미지·스크립트는 보이지 않을 수 있어요.

## Google Drive

노트북에서 한 번 마운트하면 서버는 `/content/drive`를 일반 폴더로 다뤄요 (`drive.mount`는 노트북 셀에서만 가능해요).

```python
from google.colab import drive
drive.mount('/content/drive')
```

- `/content` ↔ Drive 이동은 서로 다른 파일시스템이라 `cs mv`가 자동으로 "복사 후 삭제" 작업으로 처리해요.
- Drive는 쓰기가 늦게 반영될 수 있어요. 런타임을 끝내기 전에 `drive.flush_and_unmount()`를 실행하세요.

## 보안·주의

- 서버는 모든 API에 토큰을 요구해요(상수 시간 비교). 기본은 매 실행마다 **무작위 256비트 토큰**이고, `cs setup`을 쓰면 **고정 토큰**을 비밀(Secrets)로 넣어요. 터널 URL은 공개 주소라서 토큰이 곧 열쇠예요. 수동 모드에서는 노트북 출력에 토큰이 찍히니 공유 전에 출력을 지우세요. 자동 모드에서는 토큰이 출력되지 않아요.
- GitHub 토큰은 `gist` 권한만 주세요. 주소를 담은 Gist는 비공개(secret)이지만 링크를 아는 사람은 볼 수 있으니, Gist에는 **주소만** 들어가고 접속 토큰은 들어가지 않아요(주소를 알아도 토큰 없이는 접근할 수 없어요).
- 모든 경로는 서버 루트 안으로 제한돼요. `..`은 거부하고, 루트 밖을 가리키는 심볼릭 링크는 따라가지 않아요(읽기·쓰기·압축 모두). 압축 해제도 링크 항목을 건너뛰고 경로 탈출을 막아요.
- Cloudflare 터널의 요청 본문 한도(알려진 값 약 100 MB) 때문에 업로드를 32 MiB 청크로 나눠요.
- 원격 셸 기능은 없어요. 유휴 방지(keep-alive) 우회도 넣지 않았어요. 무료 Colab 약관은 원격 접속 용도와 파일 호스팅 용도를 제한하니, **본인 작업 파일(데이터셋·모델·결과물)을 옮기고 관리하는 용도**로만 쓰세요. 정확한 조항은 직접 확인하세요.

## AI 연동 (MCP)

AI 어시스턴트가 서버의 파일과 작업을 다루게 하려면 [`mcp/`](mcp/README.md)의 MCP 서버를 쓰세요(Python + FastMCP). 명령 실행 도구는 일부러 넣지 않았어요.

## 문제 해결

| 증상 | 원인과 해결 |
|---|---|
| `GLIBC_2.xx not found` | 바이너리를 최신 배포판에서 빌드한 경우예요. 릴리스 파일(`ubuntu-22.04` 빌드)을 쓰거나 Colab에서 직접 빌드하세요 |
| `unauthorized: wrong or missing token` | 토큰이 달라요. 자동 모드는 노트북 비밀의 `CS_TOKEN`과 `cs setup`을 한 PC의 값이 같은지, 수동 모드는 `cs connect`를 다시 실행하세요 |
| `the server shut down … ago` | 서버가 꺼졌어요. 노트북 서버 셀을 다시 실행하면 새 주소가 자동으로 올라가요 |
| `not connected yet` | `cs setup` 또는 `cs connect`를 한 번도 안 했어요 |
| `ENDPOINT` 줄이 안 나와요 | 터널 주소를 기다리는 중이거나 인터넷이 막혔어요. Kaggle은 Internet을 켜고 전화번호 인증을 확인하세요 |
| cloudflared 다운로드 실패 | 네트워크 제한이에요. `--cloudflared <경로>`로 직접 받은 파일을 지정하세요 |
| 자동 재연결이 안 돼요 | 노트북 비밀 3개가 모두 있는지, GitHub 토큰에 `gist` 권한이 있는지, Colab *노트북 액세스*가 켜졌는지 확인하세요. 수동 `cs connect`는 자동 모드를 꺼요. 다시 켜려면 `cs setup` |
| 포트가 사용 중이에요 | `cs serve --port <다른 포트>` |
| 서버에 `.cs-part` 파일이 남았어요 | 중단된 업로드 조각이에요. 같은 `cs put`을 다시 하면 이어서 올라가요. 필요 없으면 `cs rm`으로 지우세요 |
| Drive에 쓴 게 안 보여요 | Drive 쓰기는 늦게 반영돼요. `drive.flush_and_unmount()`를 실행하세요 |
| Windows에서 앱이 안 열려요 | SmartScreen에서 *추가 정보 → 실행*을 눌러요 |
| 데스크톱 앱 글자가 영어예요 | PC에 CJK 글꼴(맑은 고딕, Noto Sans CJK 등)이 없어서예요 |
| Firefox 앱이 기본 브라우저로 열려요 | Firefox를 못 찾은 거예요. PATH에 `firefox`를 추가하거나 설치하세요 |

## 빌드·테스트

```
cargo build --release          # 결과: target/release/cs (Windows는 cs.exe)
cargo build --release --features desktop --bin cs-desktop   # 데스크톱 앱 (Linux/Windows)
cargo test                     # 단위 테스트 (샌드박스, 터널 파서, 압축 경로, sync, tail 등)
cargo test --features desktop --test desktop   # 데스크톱 end-to-end (창 없이 실제 서버와 구동, Linux)
bash tests/integration.sh target/debug/cs      # 실제 서버+클라이언트 end-to-end (Linux, 183개 검사)
```

> **Colab용 Linux 바이너리는 Colab과 같은 OS(Ubuntu 22.04, glibc 2.35)에서 빌드해야 해요.**
> 최신 배포판에서 빌드하면 `GLIBC_2.xx not found`로 Colab에서 실행되지 않아요. `.github/workflows/ci.yml`이 `ubuntu-22.04`에서 빌드하도록 되어 있어요.
> 릴리스 없이 쓰려면 노트북에서 직접 빌드할 수도 있어요 (몇 분 걸려요):
> `!curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal` 후 `!~/.cargo/bin/cargo install --git <저장소 URL> --locked`

## 알려진 한계

- 멀티 커넥션 URL 다운로드는 재시도 중에는 조각 단위로 이어받지만, **작업 자체를 다시 시작하면 처음부터** 받아요. (단일 연결 `-c 1`은 `.cs-part`에서 이어받아요.)
- 압축 해제는 `.zip`, `.tar`, `.tar.gz`/`.tgz`만 지원해요 (`.zst` 등은 아직).
- `cs serve`의 터널은 cloudflared quick tunnel이에요. 런타임이 재시작되면 URL이 바뀌어요. `cs setup`을 해 두면 자동으로 따라가지만, 설정하지 않은 수동 모드에서는 `cs connect`를 다시 해야 해요.
- Colab 노트북을 켜는 것 자체는 자동화할 수 없어요(브라우저에서 셀 실행 필요).
- Kaggle은 노트북이 준비돼 있지만 실제 Kaggle 환경에서는 아직 검증하지 못했어요(Internet ON, 전화번호 인증 필요). 서버가 환경에 맞는 안내를 출력해요.
- 데스크톱 앱의 메모장은 5 MiB까지의 UTF-8 텍스트만 열어요(큰 파일은 다운로드). 캡처 도구는 이 앱의 화면만 찍어요(PC 전체 화면은 아니에요).
- 실제 Colab, Kaggle, cloudflared, GitHub Gist와의 연동은 아직 직접 검증하지 못했어요(Gist는 목 서버로 테스트).
- 데스크톱 앱은 Linux 헤드리스 테스트와 Xvfb 스크린샷으로 확인했어요. Windows 빌드는 CI에서만 검증돼요.
