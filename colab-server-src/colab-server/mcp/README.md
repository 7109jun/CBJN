# Colab Server MCP

AI 어시스턴트(Claude 등)가 **Colab Server(`cs`)를 제어**할 수 있게 해 주는 MCP 서버예요. Python + FastMCP로 만들었고, 내부에서 `cs` 명령을 호출해요. 그래서 자동 재연결(Gist), 토큰, 이어올리기 같은 동작이 터미널에서 쓸 때와 똑같아요.

```
AI 클라이언트 ⇄ (stdio) ⇄ server.py ⇄ cs ⇄ 터널 ⇄ Colab/Kaggle의 cs serve
```

## 준비

1. `cs`를 설치하고 연결해 두세요: `cs setup`(자동 재연결) 또는 `cs connect`. 자세한 건 상위 README를 보세요.
2. Python 3.10 이상에서 `pip install -r mcp/requirements.txt`

## 클라이언트에 등록

Claude Code:

```bash
claude mcp add colab-server \
  --env CS_BIN=/path/to/cs \
  --env CS_MCP_LOCAL_ROOT=$HOME/colab-work \
  -- python3 /path/to/mcp/server.py
```

Claude Desktop 등 JSON 설정을 쓰는 클라이언트:

```json
{
  "mcpServers": {
    "colab-server": {
      "command": "python3",
      "args": ["/path/to/mcp/server.py"],
      "env": { "CS_BIN": "/path/to/cs", "CS_MCP_LOCAL_ROOT": "/home/me/colab-work" }
    }
  }
}
```

Windows는 `command`를 `python`, 경로를 `C:\\...\\server.py`, `CS_BIN`을 `cs.exe` 경로로 바꾸세요.

## 환경 변수

| 이름 | 기본값 | 설명 |
|---|---|---|
| `CS_BIN` | `cs` | cs 실행 파일 |
| `CS_MCP_LOCAL_ROOT` | 실행 폴더 | AI가 읽고 쓸 수 있는 **내 PC 폴더**. 이 밖의 경로는 거부해요 |
| `CS_MCP_TIMEOUT` | `900` | 전송 명령 제한 시간(초). 넘어가면 중단하고, 같은 명령을 다시 하면 이어서 해요 |
| `CS_URL`, `CS_TOKEN` | | 저장된 연결 대신 쓸 서버 주소·토큰(CLI와 동일) |

## 도구

| 도구 | 하는 일 |
|---|---|
| `cs_info` | 서버·디스크·Drive 상태, 연결 확인 |
| `cs_ls`, `cs_read`, `cs_tail` | 목록, 텍스트 파일 읽기(기본 100 KB까지), 로그 끝부분 |
| `cs_write`, `cs_mkdir`, `cs_copy`, `cs_move` | 서버 파일 만들기·수정·복사·이동 |
| `cs_delete` | 삭제(되돌릴 수 없음). 폴더는 `recursive=True`, 서버 루트와 Drive 루트는 거부 |
| `cs_upload`, `cs_download` | 내 PC ⇄ 서버 전송(이어올리기·이어받기) |
| `cs_download_url` | **서버가** URL을 받아요(8연결, sha256, 압축 해제). 작업 번호를 돌려줘요 |
| `cs_jobs`, `cs_wait_job`, `cs_cancel_job` | 백그라운드 작업 확인·대기·취소 |
| `cs_sync` | 폴더 동기화. **기본값이 미리 보기(`dry_run=True`)** |
| `cs_save`, `cs_restore` | 작업 폴더를 tar.gz/zip으로 저장하고 새 런타임에서 복원 |

## 안전 설계

- **명령·노트북 셀 실행 도구는 일부러 없어요.** 원격 코드 실행은 Colab Server의 목적이 아니고 무료 Colab 약관이 제한해요.
- 내 PC 경로는 `CS_MCP_LOCAL_ROOT` 안으로 제한하고, 서버 경로는 `/`로 시작해야 하며 `..`를 거부해요.
- 접속 토큰과 GitHub 토큰은 도구 출력에서 가려요.
- 삭제·덮어쓰기 도구는 MCP 도구 설명에 `destructive` 표시가 있어서, 클라이언트가 실행 전에 확인을 받을 수 있어요.
- `cs_download_url`은 http(s)만 받아요.

## 테스트

```bash
CS_BIN=target/debug/cs python3 mcp/test_mcp.py
```

실제 `cs serve`(터널 없음)를 띄우고 모든 도구를 MCP 클라이언트로 호출해요(31개 검사). 실제 Colab·Kaggle에서는 아직 검증하지 못했어요.
