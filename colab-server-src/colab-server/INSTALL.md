# Colab Server 설치 가이드 (Windows · Linux)

## 시작하기 전에

Colab Server는 두 곳에 설치돼요. **내 PC**에는 `cs`(명령어)와 선택으로 `cs-desktop`(데스크톱 앱)을, **Colab·Kaggle 노트북**에는 서버 역할을 하는 `cs`를 올려요. 노트북 쪽은 노트북 셀이 알아서 받아 오므로 직접 설치할 일이 거의 없어요.

### 어떤 파일이 필요한가요?

| 파일 | 어디에 | 용도 |
| --- | --- | --- |
| `cs-linux-x86_64` | Linux PC, Colab/Kaggle | 명령어와 서버. 노트북은 이 파일을 내려받아 써요 |
| `cs-windows-x86_64.exe` | Windows PC | 명령어(`cs.exe`로 이름을 바꿔 써요) |
| `cs-desktop-linux-x86_64` | Linux PC | 데스크톱 앱(선택) |
| `cs-desktop-windows-x86_64.exe` | Windows PC | 데스크톱 앱(선택) |

### 설치 방법은 두 가지예요

| 방법 | 장점 | 지금 가능한가요? |
| --- | --- | --- |
| **A. 빌드된 파일 받기** | 가장 쉬워요. Rust가 필요 없어요 | **아직 아니에요.** 저장소에 릴리스(`v*` 태그)가 올라가야 해요 |
| **B. 소스에서 빌드** | 항상 가능해요 | 가능해요. Rust 설치와 몇 분의 빌드 시간이 필요해요 |

> **현재 상태**: 저장소(`7109jun/CBJN`)에는 아직 릴리스가 없어요. 그래서 방법 A의 다운로드 주소와, 노트북이 바이너리를 받아 오는 셀은 릴리스를 올리기 전까지 동작하지 않아요. 아래 가이드는 A와 B를 모두 적었고, 지금 당장 시작하려면 B를 따르세요. 노트북 쪽 대안은 "노트북(서버) 쪽 준비" 섹션에 있어요.

### 지원 환경

- **내 PC**: Linux(x86\_64), Windows(x86\_64). 데스크톱 앱도 같아요.
- **서버**: Colab과 Kaggle의 Linux. 서버를 Windows PC에서 돌리는 건 지원하지 않아요.
- 배포용 Linux 바이너리는 Ubuntu 22.04에서 빌드돼요. 그보다 오래된 배포판(glibc 2.35 미만)에서는 `GLIBC_… not found` 오류가 날 수 있어요. 그럴 땐 소스에서 빌드하세요.

## Linux 설치

터미널에서 진행해요. 아래 명령은 Ubuntu/Debian 계열 기준이고, 다른 배포판은 패키지 이름만 바꾸면 돼요.

### 방법 A. 빌드된 파일 받기 (릴리스가 올라온 뒤)

1. 릴리스 페이지(`https://github.com/7109jun/CBJN/releases`)에서 `cs-linux-x86_64`를 받아요. 데스크톱 앱도 쓰면 `cs-desktop-linux-x86_64`도 받아요.
2. 실행 권한을 주고 PATH에 있는 폴더로 옮겨요.

```bash
cd ~/Downloads
chmod +x cs-linux-x86_64 cs-desktop-linux-x86_64

# 관리자 권한이 있을 때: 모든 사용자가 쓸 수 있게
sudo install -m 755 cs-linux-x86_64 /usr/local/bin/cs
sudo install -m 755 cs-desktop-linux-x86_64 /usr/local/bin/cs-desktop

# 관리자 권한이 없을 때: 내 계정만
mkdir -p ~/.local/bin
install -m 755 cs-linux-x86_64 ~/.local/bin/cs
install -m 755 cs-desktop-linux-x86_64 ~/.local/bin/cs-desktop
```

`~/.local/bin`을 쓸 때 `cs: command not found`가 나오면 PATH에 없는 거예요. 쉼에 맞게 한 줄을 추가하고 쉼을 다시 열어 주세요.

```bash
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc   # zsh는 ~/.zshrc
```

### 방법 B. 소스에서 빌드 (지금 바로 가능)

**1단계. 빌드 도구 설치**

```bash
sudo apt update
sudo apt install -y build-essential git curl pkg-config
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # 설치 물음에는 1번(기본)
source "$HOME/.cargo/env"
rustc --version                                                    # 1.85 이상이어야 해요
```

이 프로젝트는 Rust 2024 edition을 써서 오래된 Rust로는 빌드되지 않아요. `rustup update`로 최신 stable을 쓰세요. Fedora는 `sudo dnf install gcc git curl`, Arch는 `sudo pacman -S base-devel git curl`이 어느 정도 같은 역할이에요(이 환경에서는 확인하지 못했어요).

**2단계. 소스 받고 빌드**

```bash
git clone https://github.com/7109jun/CBJN.git
cd CBJN/colab-server-src/colab-server

cargo build --release --locked                                       # cs  (target/release/cs)
cargo build --release --locked --features desktop --bin cs-desktop   # 데스크톱 앱(선택)
```

처음 빌드는 의존 패키지를 내려받아 몇 분 걸려요. `--locked`는 `Cargo.lock`에 고정된 버전만 쓰게 해서, CI와 같은 의존성으로 빌드하게 해줘요.

**3단계. PATH에 두기**

```bash
sudo install -m 755 target/release/cs /usr/local/bin/cs
sudo install -m 755 target/release/cs-desktop /usr/local/bin/cs-desktop   # 빌드했다면
# 권한이 없으면 /usr/local/bin 대신 ~/.local/bin (위 방법 A와 동일)
```

`cargo install --path . --locked`도 되지만 바이너리가 `~/.cargo/bin`에 설치돼요(보통 이미 PATH에 있어요). 데스크톱 앱은 `cargo install --path . --locked --features desktop --bin cs-desktop`이에요.

### 데스크톱 앱을 쓸 때

`cs`는 시스템 라이브러리(libc 등)만 쓰지만, `cs-desktop`은 화면을 그리려고 실행할 때 X11 또는 Wayland, OpenGL, xkbcommon 같은 라이브러리를 찾아요. 일반 데스크톱 배포판에는 보통 들어 있어요. 없다고 나오면 이렇게 설치해 보세요(Ubuntu 기준, 패키지 이름은 배포판마다 달라요).

```bash
sudo apt install -y libxkbcommon-x11-0 libgl1 libx11-6 libwayland-client0
```

한글을 제대로 보려면 CJK 글꼴이 필요해요. 없으면 화면 글자가 영어로 표시돼요.

```bash
sudo apt install -y fonts-noto-cjk
```

화면이 뜨는지만 확인하려면 지금 단계에서 `cs-desktop`을 실행해 보세요. 연결 정보가 없으면 “Colab Server에 연결” 창이 떠서 URL과 토큰을 입력하거나 *자동으로 다시 찾기*를 누르라고 안내해요. `cs setup`을 한 뒤에는 이 창 없이 바로 연결돼요.

### 설정 파일은 어디에 저장되나요?

`~/.config/cs/profile.json`에 저장되고 내 계정만 읽을 수 있는 권한(0600)으로 만들어져요. 여기에 접속 토큰과 GitHub 토큰이 들어 있으니 남에게 보내지 마세요.

## Windows 설치

**PowerShell**에서 진행해요(시작 메뉴에서 “PowerShell” 검색). 관리자 권한은 필요 없어요. 아래는 Windows 10/11 64비트 기준이에요.

### 방법 A. 빌드된 파일 받기 (릴리스가 올라온 뒤)

**1단계. 파일 받기**

릴리스 페이지(`https://github.com/7109jun/CBJN/releases`)에서 `cs-windows-x86_64.exe`를 받아요. 데스크톱 앱도 쓰면 `cs-desktop-windows-x86_64.exe`도 받아요. 받은 파일은 보통 `Downloads` 폴더예요.

**2단계. 전용 폴더에 두고 이름 바꾸기**

```powershell
$bin = "$env:LOCALAPPDATA\Programs\cs"
New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item "$env:USERPROFILE\Downloads\cs-windows-x86_64.exe" "$bin\cs.exe"
Copy-Item "$env:USERPROFILE\Downloads\cs-desktop-windows-x86_64.exe" "$bin\cs-desktop.exe"   # 데스크톱 앱(선택)
Unblock-File "$bin\*.exe"   # 다운로드한 파일에 붙는 "인터넷에서 받음" 표시 제거
```

**3단계. PATH에 추가** (내 계정만, 한 번만)

```powershell
$old = [Environment]::GetEnvironmentVariable("Path", "User")
if ($old -notlike "*$bin*") {
  [Environment]::SetEnvironmentVariable("Path", "$old;$bin", "User")
}
```

**중요**: PATH는 이미 열려 있는 창에는 반영되지 않아요. PowerShell을 **닫고 새로 열어** 주세요. 그래도 `cs`를 못 찾으면 아래를 실행해 확인해 보세요.

```powershell
Get-Command cs
```

그림으로 하려면: 시작 메뉴에서 *환경 변수 편집* 검색 → *사용자 변수*의 `Path` 선택 → *편집* → *새로 만들기* → 폴더 경로 입력 → 확인.

### 방법 B. 소스에서 빌드 (지금 바로 가능)

**1단계. 빌드 도구 설치** (처음 한 번)

Windows에서 Rust를 쓰려면 Rust와 *Visual Studio Build Tools*(C++ 도구)가 둘 다 필요해요.

```powershell
winget install --id Git.Git -e
winget install --id Rustlang.Rustup -e
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

`winget`이 없으면 수동으로 설치해요: Git은 git-scm.com, Rust는 rustup.rs의 `rustup-init.exe`, 빌드 도구는 Visual Studio Build Tools 설치 화면에서 *C++를 이용한 데스크톱 개발* 워크로드를 선택하면 돼요. 설치 후 PowerShell을 새로 열고 확인해요(Rust 1.85 이상 필요).

```powershell
rustc --version
cargo --version
```

이 명령들은 이 환경(Linux)에서는 실행해 볼 수 없어서, 패키지 ID는 바뀔 수 있어요. 실패하면 수동 설치를 쓰세요. CI에서는 `windows-latest`로 이 프로젝트가 빌드되는 것까지는 확인했어요.

**2단계. 소스 받고 빌드**

```powershell
git clone https://github.com/7109jun/CBJN.git
cd CBJN\colab-server-src\colab-server

cargo build --release --locked                                       # target\release\cs.exe
cargo build --release --locked --features desktop --bin cs-desktop   # target\release\cs-desktop.exe (선택)
```

**3단계. 폴더에 두고 PATH 추가**

```powershell
$bin = "$env:LOCALAPPDATA\Programs\cs"
New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item target\release\cs.exe $bin
Copy-Item target\release\cs-desktop.exe $bin   # 빌드했다면
$old = [Environment]::GetEnvironmentVariable("Path", "User")
if ($old -notlike "*$bin*") { [Environment]::SetEnvironmentVariable("Path", "$old;$bin", "User") }
```

PowerShell을 닫고 새로 열면 `cs`를 쓸 수 있어요.

### 데스크톱 앱 (cs-desktop.exe)

- 탐색기에서 더블클릭해도 되고, PowerShell에서 `cs-desktop`을 입력해도 돼요. 콘솔 창 없이 앱 창만 뜨는 형태로 빌드돼요.
- 시작 메뉴에 넣으려면 `cs-desktop.exe`를 오른쪽 클릭 → *바로 가기 만들기*(또는 *시작 화면에 고정*)를 고르면 돼요.
- 한글 글꼴은 Windows에 기본으로 있는 글꼴(맑은 고딕 등)을 찾아 써요.

### SmartScreen 경고가 뜨면

이 파일은 디지털 서명이 되어 있지 않아서, 처음 실행할 때 “Windows의 PC 보호” 창이 뜨 수 있어요. 창에서 *추가 정보* → *그래도 실행*을 누르면 돼요. 2단계의 `Unblock-File`을 했다면 보통 뜨지 않아요. 다운로드한 파일이 정말 내가 아는 저장소의 릴리스에서 받은 것인지 만남한 뒤에만 실행하세요.

### 설정 파일은 어디에 저장되나요?

`%APPDATA%\cs\profile.json`(보통 `C:\Users\이름\AppData\Roaming\cs\profile.json`)에 저장돼요. 여기에 접속 토큰과 GitHub 토큰이 들어 있으니 남에게 보내지 마세요.

## 설치 확인과 첫 연결

### 1. 설치 확인 (Linux·Windows 공통)

터미널(Windows는 PowerShell)을 **새로 열고**:

```bash
cs --version      # 예: cs 0.1.0
cs --help         # 명령 목록
```

버전이 출력되면 설치가 끝난 거예요. `command not found`(Linux) 또는 `'cs' 용어는 … 인식되지 않습니다`(Windows)가 나오면 PATH 설정을 다시 확인하세요.

### 2. GitHub 토큰 만들기

런타임이 바뀔 때 새 주소를 자동으로 전달하려면 비공개 Gist가 필요해요. 그래서 `gist` 권한만 있는 토큰을 하나 만들어요.

1. GitHub → *Settings* → *Developer settings* → *Personal access tokens* → *Tokens (classic)* → *Generate new token (classic)*
2. 이름은 아무거나(예: `colab-server`), 권한은 **`gist` 하나만** 체크
3. 만들어진 `ghp_...` 토큰을 복사해 두세요. 다시 볼 수 없어요.

### 3. cs setup 실행 (한 번만)

```bash
# Linux
cs setup --github-token ghp_xxxxxxxxxxxxxxxx
```

```powershell
# Windows PowerShell
cs setup --github-token ghp_xxxxxxxxxxxxxxxx
```

성공하면 비공개 Gist와 고정 접속 토큰을 만들고 노트북에 넣을 비밀값 3개를 보여줘요. **이 값들을 복사해 두세요.**

```text
automatic reconnect is set up (secret gist <id>).

Add these three secrets to your notebook runtime, then run the notebook cell:
  CS_TOKEN         <고정 접속 토큰>
  CS_GITHUB_TOKEN  (방금 쓴 GitHub 토큰)
  CS_GIST_ID       <gist id>
```

토큰을 쉘 기록에 남기고 싶지 않다면 환경변수로 넘길 수도 있어요.

```bash
export CS_GITHUB_TOKEN=ghp_xxxxxxxx && cs setup          # Linux
```

```powershell
$env:CS_GITHUB_TOKEN="ghp_xxxxxxxx"; cs setup           # Windows PowerShell
```

### 4. 노트북에 비밀값 등록

| 이름 | 값 |
| --- | --- |
| `CS_TOKEN` | `cs setup`이 출력한 고정 접속 토큰 |
| `CS_GITHUB_TOKEN` | 위에서 만든 `ghp_...` 토큰 |
| `CS_GIST_ID` | `cs setup`이 출력한 Gist id |

- **Colab**: 노트북 왼쪽 사이드바의 키 아이콘 → *보안 비밀*에 세 개를 추가하고 각각 *노트북 액세스*를 켭니다.
- **Kaggle**: 노트북 메뉴 *Add-ons → Secrets*에 세 개를 추가하고 이 노트북에 연결(attach)합니다.

### 5. 연결 확인

노트북 서버 셀을 실행하고 `ENDPOINT https://….trycloudflare.com` 줄이 보이면, 내 PC에서:

```bash
cs info
cs ls -l /
```

서버 버전·디스크 정보가 나오면 연결 성공이에요. 데스크톱 앱은 `cs-desktop`을 실행하면 같은 연결 정보로 바로 연결돼요.

### 비밀값 없이 쓸 때 (수동 연결)

비밀값을 등록하지 않으면 서버는 매번 무작위 토큰을 쓰고 노트북 출력에 `CONNECT cs connect <url> --token <토큰>` 줄을 보여줘요. 그 줄을 내 PC에서 그대로 실행하면 돼요. 런타임을 다시 켜면 주소가 바뀌니 매번 다시 실행해야 해요. (수동 연결을 하면 자동 재연결이 꺼지고, 다시 켜려면 `cs setup`을 다시 실행해요.)

## 노트북(서버) 쪽 준비

노트북은 저장소의 `colab/cs-server.ipynb`(Colab), `colab/cs-server-kaggle.ipynb`(Kaggle)예요. Colab에서는 *파일 → 노트북 업로드*(또는 GitHub 탭), Kaggle에서는 *Import Notebook*으로 열어요.

### 노트북이 하는 일

노트북의 설치 셀은 이 주소에서 서버 바이너리를 받아 `/tmp/cs`로 실행해요.

```text
https://github.com/7109jun/CBJN/releases/latest/download/cs-linux-x86_64
```

즉 **릴리스가 있어야** 노트북이 동작해요. 릴리스가 없으면 이 셀이 `HTTP Error 404`로 실패해요.

### 방법 1. 릴리스 올리기 (권장)

저장소 관리자가 `v` 태그를 푸시하면 CI가 자동으로 빌드해서 릴리스에 파일 4개를 올려요. 한 번만 하면 노트북은 수정 없이 쓰여요.

```bash
git tag v0.1.0
git push origin v0.1.0
```

CI가 끝나면 릴리스 페이지에 파일이 생겨요. 내 포크를 쓴다면 노트북의 `REPO = "7109jun/CBJN"`을 내 저장소로 바꿔요.

### 방법 2. 릴리스 없이 쓰기 (Colab, Drive에 한 번 빌드해 두기)

릴리스가 없을 때는 Colab 안에서 한 번 빌드하고 결과를 Drive에 저장해 두면, 이후는 복사만 하면 돼요. 노트북 설치 셀의 `urllib.request.urlretrieve(...)` 부분 대신 아래를 넣으세요(Drive를 먼저 마운트해야 해요).

```python
import os, shutil, subprocess

SAVED = "/content/drive/MyDrive/cs-bin/cs"      # 한 번 빌드하면 여기에 남아요
BIN = "/tmp/cs"

if not os.path.exists(SAVED):
    os.makedirs(os.path.dirname(SAVED), exist_ok=True)
    subprocess.run("curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal", shell=True, check=True)
    subprocess.run(
        "rm -rf /tmp/CBJN && git clone --depth 1 https://github.com/7109jun/CBJN.git /tmp/CBJN "
        "&& cd /tmp/CBJN/colab-server-src/colab-server "
        "&& ~/.cargo/bin/cargo build --release --locked",
        shell=True, check=True)
    shutil.copy("/tmp/CBJN/colab-server-src/colab-server/target/release/cs", SAVED)

shutil.copy(SAVED, BIN)
os.chmod(BIN, 0o755)
```

- 처음 빌드는 몇 분 걸려요. 이후 실행에서는 Drive에서 복사만 해서 몇 초면 끝내요.
- 이 코드는 실제 Colab에서 아직 실행해 보지 못했어요. 같은 방식(`cargo build --release --locked`)이 Linux에서 빌드되는 것은 확인했지만, Colab 안에서의 시간·의존성은 확인하지 못했어요.
- Drive의 `cs-bin/cs`는 올린 뒤 업데이트하려면 지우고 다시 실행하면 돼요.

### Kaggle에서 릴리스 없이 쓸 때

Kaggle에는 Drive가 없어요. 가장 쉽은 길은 방법 1(릴리스)이에요. 릴리스 없이 쓰려면 Internet를 켜고 위 빌드 코드에서 `SAVED`를 `/kaggle/working/cs`로 바꾸면 돼요. 다만 노트북 세션이 끝나면 사라지니 매번 빌드해야 해요. 빌드한 파일을 Kaggle Dataset으로 올려 *Add Data*로 붙이는 방법도 있지만 이 가이드에서는 확인하지 못했어요.

### 노트북 실행 순서

1. (Colab, 선택) Drive 마운트 셀
2. 비밀값 읽기 셀
3. 설치·서버 실행 셀 — 계속 실행 상태로 두세요
4. `ENDPOINT` 줄이 나오면 내 PC에서 `cs info`

자세한 내용은 활용 가이드의 “Colab에서 실행하기”와 “Kaggle에서 실행하기” 섹션을 보세요.

## 업데이트·제거·설치 문제 해결

### 업데이트

- **빌드된 파일**: 새 릴리스 파일을 받아 설치 때와 같은 위치에 덮어쓰면 돼요(Windows는 실행 중인 앱을 먼저 닫아야 덮어써져요).
- **소스 빌드**: 저장소 폴더에서 `git pull` 후 다시 빌드하고 복사해요.
- 설정 파일(`profile.json`)은 그대로 쓰이므로 `cs setup`을 다시 할 필요 없어요.
- 노트북 쪽은 매번 릴리스의 최신 파일을 받으니 알아서 최신이 돼요. PC와 서버 버전이 크게 다르면 `cs info`로 서버 버전을 확인해 보세요.

```bash
cd CBJN && git pull
cd colab-server-src/colab-server && cargo build --release --locked
```

### 제거

**Linux**

```bash
sudo rm -f /usr/local/bin/cs /usr/local/bin/cs-desktop
rm -f ~/.local/bin/cs ~/.local/bin/cs-desktop ~/.cargo/bin/cs ~/.cargo/bin/cs-desktop
rm -rf ~/.config/cs          # 저장된 연결 정보(토큰 포함) 삭제
rm -rf ~/.cache/cs           # 자동으로 받은 cloudflared 등 (있을 때)
```

**Windows (PowerShell)**

```powershell
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\Programs\cs"
Remove-Item -Recurse -Force "$env:APPDATA\cs"          # 저장된 연결 정보(토큰 포함)
# PATH에서 제거: 환경 변수 편집 → 사용자 변수 Path에서 해당 폴더 줄 삭제
```

**인터넷 쪽 정리(권장)**: 그만 쓴다면 GitHub에서 `cs setup`이 만든 비공개 Gist를 지우고, 만든 토큰을 *Tokens*에서 폐기하세요. 노트북의 비밀값 3개도 지우세요.

### 자주 나는 문제

| 증상 | 원인과 해결 |
| --- | --- |
| `cs: command not found` / Windows의 "인식되지 않습니다" | PATH에 없거나, PATH 수정 뒤 터미널을 새로 열지 않았어요. 터미널을 닫고 다시 열어 확인하세요 |
| `Permission denied` (Linux) | `chmod +x` 또는 `install -m 755`를 안 했어요 |
| `GLIBC_2.xx not found` (Linux) | 배포판이 너무 오래됐어요(Ubuntu 22.04 미만). 소스에서 빌드하세요 |
| `error: package ... requires rustc 1.85 or newer` | Rust가 오래됐어요. `rustup update` |
| `linker 'cc' not found` (Linux) | C 컴파일러가 없어요. `sudo apt install build-essential` |
| `linker 'link.exe' not found` (Windows) | Visual Studio Build Tools의 C++ 도구가 없어요. 위 1단계의 워크로드를 설치하세요 |
| 데스크톱 앱이 안 뜨고 라이브러리 오류 (Linux) | X11/Wayland/OpenGL 라이브러리가 없어요. Linux 섬션의 "데스크톱 앱을 쓸 때"를 보세요 |
| 데스크톱 앱 글자가 영어로 나와요 | CJK 글꼴이 없어요. Linux는 `fonts-noto-cjk` 설치 |
| 노트북 설치 셀이 `HTTP Error 404` | 저장소에 릴리스가 아직 없어요. "노트북(서버) 쪽 준비"의 방법 1 또는 2 |
| `not connected yet` | `cs setup` 또는 `cs connect`를 아직 안 했어요 |
| `unauthorized` | PC의 토큰과 노트북 비밀값 `CS_TOKEN`이 달라요. 같은 값인지 확인하세요 |
| `the server shut down … ago` | 노트북 서버 셀을 다시 실행하세요 |

그 밖의 사용 중 문제는 [README](README.md)의 "문제 해결" 표를 보세요.
