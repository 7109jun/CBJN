# Colab Server (`cs`)

Colab(나중에 Kaggle) 런타임 안에서 작은 서버를 띄우고, **내 PC의 터미널에서 파일을 관리**하게 해주는 Rust 도구예요.
파일 생성·수정·삭제, 폴더 다운로드/업로드, 인터넷 파일 다운로드(멀티 커넥션·이어받기), Google Drive 접근을 지원해요.

```
[내 PC: cs ls / put / get / dl ...]  ⇄  HTTPS  ⇄  [cloudflared 터널]  ⇄  [Colab: cs serve]
```

하나의 바이너리 `cs`에 서버(`cs serve`)와 클라이언트 명령이 같이 들어 있어요.

| | Linux | Windows |
|---|---|---|
| 클라이언트 (`cs ls`, `cs put` ...) | 지원 | 지원 |
| 서버 (`cs serve`) | 지원 (Colab) | 미지원 |

## 빠른 시작

**1. Colab 노트북에서 서버 실행** — `colab/cs-server.ipynb`를 열어 셀을 실행하면 이런 줄이 출력돼요.

```
cs connect https://quiet-river-1234.trycloudflare.com --token 3f9a...
```

**2. 내 PC에서 한 번만 연결**

```
cs connect https://quiet-river-1234.trycloudflare.com --token 3f9a...
```

**3. 사용**

```
cs info                                   # 디스크, Drive 마운트 상태
cs ls -l /                                # 목록
cs put ./dataset /data                    # 업로드 (폴더 가능, 이어올리기)
cs get /outputs ./outputs                 # 폴더 다운로드 (tar.gz로 스트리밍해 바로 풀어줘요)
cs dl https://example.com/model.zip /models/ -x      # 런타임이 직접 다운로드 + 압축 해제
cs cp /outputs /drive/MyDrive/backup      # 서버 안에서 복사 (진행률 표시)
cs edit /train.py                         # 로컬 $EDITOR로 수정 후 저장
```

경로는 서버 루트(기본 `/content`) 기준이에요. Drive는 `/drive/MyDrive/...`로 접근해요.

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
| `jobs [id]`, `wait <id>`, `cancel <id>` | 백그라운드 작업(dl, cp, Drive로 이동) 관리. 클라이언트를 닫아도 서버에서 계속 돌아요 |

## Google Drive

노트북에서 한 번 마운트하면 서버는 `/content/drive`를 일반 폴더로 다뤄요 (`drive.mount`는 노트북 셀에서만 가능해요).

```python
from google.colab import drive
drive.mount('/content/drive')
```

- `/content` ↔ Drive 이동은 서로 다른 파일시스템이라 `cs mv`가 자동으로 "복사 후 삭제" 작업으로 처리해요.
- Drive는 쓰기가 늦게 반영될 수 있어요. 런타임을 끝내기 전에 `drive.flush_and_unmount()`를 실행하세요.

## 보안·주의

- 서버는 매 실행마다 **무작위 256비트 토큰**을 만들고 모든 API에 요구해요(상수 시간 비교). 터널 URL은 공개 주소라서 토큰이 곧 열쇠예요. 노트북 출력에 토큰이 찍히니 노트북을 공유하기 전에 출력을 지우세요.
- 모든 경로는 서버 루트 안으로 제한돼요. `..`은 거부하고, 루트 밖을 가리키는 심볼릭 링크는 따라가지 않아요(읽기·쓰기·압축 모두). 압축 해제도 링크 항목을 건너뛰고 경로 탈출을 막아요.
- Cloudflare 터널의 요청 본문 한도(알려진 값 약 100 MB) 때문에 업로드를 32 MiB 청크로 나눠요.
- 원격 셸 기능은 없어요. 유휴 방지(keep-alive) 우회도 넣지 않았어요. 무료 Colab 약관은 원격 접속 용도와 파일 호스팅 용도를 제한하니, **본인 작업 파일(데이터셋·모델·결과물)을 옮기고 관리하는 용도**로만 쓰세요. 정확한 조항은 직접 확인하세요.

## 빌드·테스트

```
cargo build --release          # 결과: target/release/cs (Windows는 cs.exe)
cargo test                     # 단위 테스트 (샌드박스, 터널 파서, 압축 경로 등)
tests/integration.sh           # 실제 서버+클라이언트 end-to-end (Linux)
```

> **Colab용 Linux 바이너리는 Colab과 같은 OS(Ubuntu 22.04, glibc 2.35)에서 빌드해야 해요.**
> 최신 배포판에서 빌드하면 `GLIBC_2.xx not found`로 Colab에서 실행되지 않아요. `.github/workflows/ci.yml`이 `ubuntu-22.04`에서 빌드하도록 되어 있어요.
> 릴리스 없이 쓰려면 노트북에서 직접 빌드할 수도 있어요 (몇 분 걸려요):
> `!curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal` 후 `!~/.cargo/bin/cargo install --git <저장소 URL> --locked`

## 알려진 한계

- 멀티 커넥션 URL 다운로드는 재시도 중에는 조각 단위로 이어받지만, **작업 자체를 다시 시작하면 처음부터** 받아요. (단일 연결 `-c 1`은 `.cs-part`에서 이어받아요.)
- 압축 해제는 `.zip`, `.tar`, `.tar.gz`/`.tgz`만 지원해요 (`.zst` 등은 아직).
- `cs serve`의 터널은 cloudflared quick tunnel이에요. 런타임이 재시작되면 URL과 토큰이 바뀌어서 `cs connect`를 다시 해야 해요.
- Kaggle은 아직 지원하지 않아요 (`Platform` 구분만 해 두었어요).
