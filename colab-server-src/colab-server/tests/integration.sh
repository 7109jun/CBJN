#!/usr/bin/env bash
# End-to-end test: starts a real `cs serve` plus a local origin server and drives it with the
# real `cs` client. Usage: tests/integration.sh [path-to-cs]   (Linux only)
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
CS="${1:-$HERE/../target/debug/cs}"
IT="$(mktemp -d)"
export XDG_CONFIG_HOME="$IT/cfg"
TOKEN=0123456789abcdef0123456789abcdef
PORT=18765; OPORT=18080
ROOT="$IT/root"; OUT="$IT/out"; WWW="$IT/www"
mkdir -p "$ROOT" "$OUT"
P=0; F=0; MOCK=; SRV2=; TP=
URL="http://127.0.0.1:$PORT"

t()   { local d=$1; shift; if "$@" >"$OUT/last.log" 2>&1; then echo "PASS $d"; P=$((P+1)); else echo "FAIL $d"; sed 's/^/     /' "$OUT/last.log" | head -6; F=$((F+1)); fi; }
tf()  { local d=$1; shift; if "$@" >"$OUT/last.log" 2>&1; then echo "FAIL $d (expected an error)"; F=$((F+1)); else echo "PASS $d"; P=$((P+1)); fi; }
tfm() { local d=$1 pat=$2; shift 2; if "$@" >"$OUT/last.log" 2>&1; then echo "FAIL $d (expected an error)"; F=$((F+1)); elif grep -qiE "$pat" "$OUT/last.log"; then echo "PASS $d"; P=$((P+1)); else echo "FAIL $d (wrong error)"; sed 's/^/     /' "$OUT/last.log" | head -4; F=$((F+1)); fi; }
same() { cmp -s "$1" "$2"; }
tree_hashes() { (cd "$1" && find . -type f | LC_ALL=C sort | while read -r f; do sha256sum "$f"; done); }
export -f tree_hashes
code() { curl -s -o /dev/null -w '%{http_code}' "$@"; }
AUTH=(-H "Authorization: Bearer $TOKEN")

cleanup() {
  mountpoint -q "$ROOT/mnt" 2>/dev/null && umount "$ROOT/mnt" 2>/dev/null
  kill $SRV $ORIGIN $MOCK $SRV2 $TP 2>/dev/null; wait 2>/dev/null
}
trap cleanup EXIT

python3 "$HERE/testsrv.py" "$WWW" $OPORT >"$IT/origin.log" 2>&1 & ORIGIN=$!
"$CS" serve --tunnel none --port $PORT --token $TOKEN --root "$ROOT" --platform generic >"$IT/server.log" 2>&1 & SRV=$!
sleep 0.5; kill -0 $ORIGIN 2>/dev/null || { echo "origin server failed to start (port $OPORT busy?)"; cat "$IT/origin.log"; exit 2; }
for i in $(seq 50); do curl -sf "$URL/healthz" >/dev/null 2>&1 && curl -sf "http://127.0.0.1:$OPORT/small.bin" -o /dev/null 2>&1 && break; sleep 0.2; done

echo "== auth"
[ "$(code "$URL/healthz")" = 200 ] && echo "PASS healthz open" && P=$((P+1)) || { echo "FAIL healthz"; F=$((F+1)); }
[ "$(code "$URL/api/system")" = 401 ] && echo "PASS no token -> 401" && P=$((P+1)) || { echo "FAIL no token"; F=$((F+1)); }
[ "$(code -H 'Authorization: Bearer nope' "$URL/api/system")" = 401 ] && echo "PASS wrong token -> 401" && P=$((P+1)) || { echo "FAIL wrong token"; F=$((F+1)); }
[ "$(code "${AUTH[@]}" "$URL/api/system")" = 200 ] && echo "PASS right token -> 200" && P=$((P+1)) || { echo "FAIL right token"; F=$((F+1)); }

echo "== connect / info"
tf  "connect with wrong token fails" "$CS" connect "$URL" --token wrongwrongwrongwrongwrong
tf  "failed connect did not save a profile" "$CS" info
t   "connect" "$CS" connect "$URL" --token $TOKEN
t   "info" bash -c "'$CS' info | grep -q generic"

echo "== text files"
t "mkdir -p" "$CS" mkdir /docs/notes
t "write --text" "$CS" write /docs/notes/a.txt --text hello
t "cat" bash -c "[ \"\$('$CS' cat /docs/notes/a.txt)\" = hello ]"
t "write from stdin" bash -c "printf 'from stdin' | '$CS' write /docs/s.txt && [ \"\$('$CS' cat /docs/s.txt)\" = 'from stdin' ]"
t "ls / ls -l" bash -c "'$CS' ls /docs | grep -q 'notes/' && '$CS' ls -l /docs/notes | grep -q 'a.txt'"
printf '#!/bin/sh\necho " edited" >> "$1"\n' > "$IT/ed1.sh"; chmod +x "$IT/ed1.sh"
t "edit saves changes" bash -c "EDITOR='$IT/ed1.sh' '$CS' edit /docs/notes/a.txt && grep -q 'hello' '$ROOT/docs/notes/a.txt' && grep -q 'edited' '$ROOT/docs/notes/a.txt'"
printf '#!/bin/sh\n"%s" write /docs/notes/a.txt --text changed-meanwhile >/dev/null\necho x >> "$1"\n' "$CS" > "$IT/ed2.sh"; chmod +x "$IT/ed2.sh"
tfm "edit detects concurrent change" "changed since" env EDITOR="$IT/ed2.sh" "$CS" edit /docs/notes/a.txt
t "concurrent change was not overwritten" grep -q changed-meanwhile "$ROOT/docs/notes/a.txt"
printf '#!/bin/sh\nexit 0\n' > "$IT/ed3.sh"; chmod +x "$IT/ed3.sh"
t "edit with no change" bash -c "EDITOR='$IT/ed3.sh' '$CS' edit /docs/notes/a.txt | grep -q 'no changes'"

echo "== upload"
head -c 3145728 /dev/urandom > "$OUT/small.bin"
head -c 73400320 /dev/urandom > "$OUT/large.bin"        # 70 MiB = 3 chunks
: > "$OUT/zero.bin"
t   "put small" "$CS" put "$OUT/small.bin" /up/small.bin
t   "small content identical" same "$OUT/small.bin" "$ROOT/up/small.bin"
t   "put large (chunked)" "$CS" put "$OUT/large.bin" /up/large.bin
t   "large content identical" same "$OUT/large.bin" "$ROOT/up/large.bin"
t   "no .cs-part left behind" bash -c "! ls '$ROOT'/up | grep -q cs-part"
t   "put zero-byte" "$CS" put "$OUT/zero.bin" /up/zero.bin
t   "zero-byte exists" test -f "$ROOT/up/zero.bin" -a ! -s "$ROOT/up/zero.bin"
tfm "put refuses to overwrite" "already exists" "$CS" put "$OUT/small.bin" /up/small.bin
t   "put -f overwrites" "$CS" put -f "$OUT/small.bin" /up/small.bin
t   "put -n skips" bash -c "'$CS' put -n '$OUT/small.bin' /up/small.bin"
cp "$OUT/small.bin" "$OUT/other.bin"
t   "put into existing dir (trailing /)" "$CS" put "$OUT/other.bin" /up/
t   "  -> /up/other.bin" same "$OUT/other.bin" "$ROOT/up/other.bin"
# resume: pre-seed the server's .cs-part with 32 MiB of ZEROS; a resuming client must keep them
head -c 33554432 /dev/zero | curl -sf -X PUT "${AUTH[@]}" --data-binary @- "$URL/api/file?path=/resume/r.bin&offset=0&final=false&total=73400320" >/dev/null
t   "put resumes from server .cs-part" "$CS" put "$OUT/large.bin" /resume/r.bin
t   "  first 32 MiB were NOT re-sent (still zeros)" cmp -n 33554432 "$ROOT/resume/r.bin" /dev/zero
t   "  remainder matches the source" cmp -i 33554432:33554432 "$OUT/large.bin" "$ROOT/resume/r.bin"
# directory upload
mkdir -p "$OUT/tree/sub/deep" "$OUT/tree/empty"
echo a > "$OUT/tree/a.txt"; echo b > "$OUT/tree/sub/b b.txt"; echo c > "$OUT/tree/sub/deep/한글 파일.txt"
ln -s /etc/passwd "$OUT/tree/link"
t   "put directory" "$CS" put "$OUT/tree" /tree
t   "  files identical" bash -c "diff <(cd '$OUT/tree' && find . -type f | sort | xargs -d '\n' sha256sum) <(cd '$ROOT/tree' && find . -type f | sort | xargs -d '\n' sha256sum)"
t   "  empty dir created" test -d "$ROOT/tree/empty"
t   "  symlink was skipped" test ! -e "$ROOT/tree/link"

echo "== download"
mkdir -p "$OUT/dl"
t "get file" "$CS" get /up/large.bin "$OUT/dl/large.bin"
t "  identical" same "$OUT/large.bin" "$OUT/dl/large.bin"
tfm "get refuses to overwrite" "already exists" "$CS" get /up/large.bin "$OUT/dl/large.bin"
t "get -f overwrites" "$CS" get -f /up/small.bin "$OUT/dl/large.bin"
head -c 10000000 "$OUT/large.bin" > "$OUT/dl/resume.bin.cs-part"
t "get resumes local .cs-part" "$CS" get /up/large.bin "$OUT/dl/resume.bin"
t "  identical after resume" same "$OUT/large.bin" "$OUT/dl/resume.bin"
t "get zero-byte" "$CS" get /up/zero.bin "$OUT/dl/zero.bin"
t "cat of a binary is byte-exact" bash -c "'$CS' cat /up/small.bin | cmp - '$OUT/small.bin'"
ln -s /etc "$ROOT/tree/linkout"
t "get directory (unpack)" "$CS" get /tree "$OUT/dl/tree"
t "  files identical" bash -c "diff <(cd '$OUT/tree' && find . -type f | sort | xargs -d '\n' sha256sum) <(cd '$OUT/dl/tree' && find . -type f | sort | xargs -d '\n' sha256sum)"
t "  empty dir recreated" test -d "$OUT/dl/tree/empty"
t "  symlink to /etc was neither followed nor created" bash -c "! find '$OUT/dl/tree' -name passwd | grep -q . && [ ! -e '$OUT/dl/tree/linkout' ]"
t "get --archive" "$CS" get --archive /tree "$OUT/dl/tree.tar.gz"
t "  archive is a valid tar.gz" bash -c "tar -tzf '$OUT/dl/tree.tar.gz' | grep -q 'tree/sub/deep'"
rm "$ROOT/tree/linkout"

echo "== server-side fs ops"
t   "mv rename" "$CS" mv /docs/s.txt /docs/s2.txt
t   "mv into dir with trailing /" "$CS" mv /docs/s2.txt /docs/notes/
t   "  moved" test -f "$ROOT/docs/notes/s2.txt"
t   "cp directory (job)" "$CS" cp /tree /tree-copy
t   "  copy identical" bash -c "diff <(cd '$ROOT/tree' && find . -type f | sort | xargs -d '\n' sha256sum) <(cd '$ROOT/tree-copy' && find . -type f | sort | xargs -d '\n' sha256sum)"
t   "cp into an existing dir nests (like unix cp)" "$CS" cp /tree /tree-copy
t   "  -> /tree-copy/tree" test -f "$ROOT/tree-copy/tree/a.txt"
tfm "repeating the same cp fails (destination exists)" "exists" "$CS" cp /tree /tree-copy
t   "cp -f merges into it" "$CS" cp -f /tree /tree-copy
tfm "mv into itself fails" "inside the source" "$CS" mv /tree-copy /tree-copy/sub
tfm "rm non-empty dir needs -r" "not empty" "$CS" rm /tree-copy
t   "rm -r" "$CS" rm -r /tree-copy
t   "  gone" test ! -e "$ROOT/tree-copy"
t   "rm file" "$CS" rm /docs/notes/s2.txt
tfm "rm missing -> not found" "no such" "$CS" rm /nope
tfm "rm / is refused" "root" "$CS" rm -r /

echo "== sandbox"
for p in '/..' '/../etc' '%2e%2e%2fetc' '/..%2f..%2fetc/passwd' '/a/../../etc'; do
  c=$(code "${AUTH[@]}" "$URL/api/list?path=$p"); [ "$c" = 400 ] && { echo "PASS reject '$p' ($c)"; P=$((P+1)); } || { echo "FAIL '$p' -> $c"; F=$((F+1)); }
done
ln -s /etc "$ROOT/evil"; ln -s /etc/passwd "$ROOT/evilfile"
tf  "ls through escaping symlink" "$CS" ls /evil
tf  "cat through escaping symlink" "$CS" cat /evilfile
tf  "put through escaping symlink dir" "$CS" put "$OUT/small.bin" /evil/pwn.bin
t   "  nothing written into /etc" test ! -e /etc/pwn.bin
tf  "archive through escaping symlink" "$CS" get /evil "$OUT/dl/evil"
tf  "put with .. path" "$CS" put "$OUT/small.bin" /../pwn.bin
t   "  nothing written outside root" test ! -e "$IT/pwn.bin"
ln -s /tmp/cs-nofollow-victim "$ROOT/trap.bin.cs-part"
echo x > "$OUT/trap.bin"
tf  "upload does not follow a symlinked .cs-part" "$CS" put "$OUT/trap.bin" /trap.bin
t   "  symlink target not created" test ! -e /tmp/cs-nofollow-victim
t   "rm removes the symlink itself, not the target" bash -c "'$CS' rm /evil && [ ! -e '$ROOT/evil' ] && [ -f /etc/passwd ] && [ -d /etc ]"
rm -f "$ROOT/evilfile" "$ROOT/trap.bin.cs-part"

echo "== url downloads (jobs)"
O="http://127.0.0.1:$OPORT"
t   "dl multi-connection (40 MiB)" "$CS" dl "$O/big.bin" /dl/
t   "  identical" same "$WWW/big.bin" "$ROOT/dl/big.bin"
t   "  used parallel range requests" bash -c "[ \$(grep -c 'REQ GET /big.bin bytes=' '$IT/origin.log') -ge 8 ]"
t   "dl -c 1 (single stream)" "$CS" dl "$O/big.bin" /dl/single.bin -c 1
t   "  identical" same "$WWW/big.bin" "$ROOT/dl/single.bin"
t   "dl via redirect" "$CS" dl "$O/redir" /dl/
t   "  identical" same "$WWW/big.bin" "$ROOT/dl/redir"
t   "dl uses Content-Disposition name" "$CS" dl "$O/cd" /dl/
t   "  file 'named file.bin' exists" test -f "$ROOT/dl/named file.bin"
t   "dl from server without Range support" "$CS" dl "$O/norange.bin" /dl/
t   "  identical" same "$WWW/norange.bin" "$ROOT/dl/norange.bin"
t   "dl survives dropped connections (multi)" "$CS" dl "$O/flaky.bin" /dl/flaky-multi.bin
t   "  identical" same "$WWW/flaky.bin" "$ROOT/dl/flaky-multi.bin"
t   "dl survives dropped connections (single, resume)" "$CS" dl "$O/flaky.bin" /dl/flaky-single.bin -c 1
t   "  identical" same "$WWW/flaky.bin" "$ROOT/dl/flaky-single.bin"
t   "dl empty file" "$CS" dl "$O/empty.bin" /dl/
t   "  exists and is empty" test -f "$ROOT/dl/empty.bin" -a ! -s "$ROOT/dl/empty.bin"
SUM=$(sha256sum "$WWW/small.bin" | cut -d' ' -f1)
t   "dl --sha256 correct" "$CS" dl "$O/small.bin" /dl/ok-sum.bin --sha256 "$SUM"
tfm "dl --sha256 wrong fails" "mismatch" "$CS" dl "$O/small.bin" /dl/bad-sum.bin --sha256 0000000000000000000000000000000000000000000000000000000000000000
t   "  no corrupt file or .cs-part kept" bash -c "[ ! -e '$ROOT/dl/bad-sum.bin' ] && [ ! -e '$ROOT/dl/bad-sum.bin.cs-part' ]"
tfm "dl 404 reported" "404" "$CS" dl "$O/missing.bin" /dl/
tfm "dl needs header" "403" "$CS" dl "$O/needs-auth" /dl/auth1.bin
t   "dl -H custom header" "$CS" dl "$O/needs-auth" /dl/auth2.bin -H "X-Secret: s3cret"
tfm "dl refuses existing without -f" "already exists" "$CS" dl "$O/small.bin" /dl/ok-sum.bin
t   "dl -f overwrites" "$CS" dl "$O/small.bin" /dl/ok-sum.bin -f
tf  "dl dest escaping the root" "$CS" dl "$O/small.bin" /../escape.bin
t   "dl -x tar.gz" "$CS" dl "$O/pack.tar.gz" /dl/t/ -x
t   "  extracted tree" test -f "$ROOT/dl/t/pack/pack/sub/deeper/c.txt"
t   "  symlink entry skipped" test ! -e "$ROOT/dl/t/pack/pack/link" -a ! -L "$ROOT/dl/t/pack/pack/link"
t   "  ../ entry did not escape" bash -c "! find '$IT' -name 'evil-tar.txt' | grep -q ."
t   "dl -x zip" "$CS" dl "$O/pack.zip" /dl/z/ -x
t   "  extracted tree" test -f "$ROOT/dl/z/pack/pack/sub/b.txt"
t   "  ../ entry did not escape" bash -c "! find '$IT' -name 'evil-zip.txt' | grep -q ."
ID=$("$CS" dl "$O/slow.bin" /dl/slow.bin -d | grep -o '[0-9]*' | head -1)
sleep 1
t   "jobs lists a running job" bash -c "'$CS' jobs | grep -q 'running'"
t   "cancel a running job" bash -c "'$CS' cancel $ID | grep -q cancelled"
t   "  cancelled download left no final file" test ! -e "$ROOT/dl/slow.bin"
t   "jobs <id> shows details" "$CS" jobs "$ID"

echo "== cross-device move (e.g. /content -> Drive)"
mkdir -p "$ROOT/mnt"
if mount -t tmpfs -o size=64m tmpfs "$ROOT/mnt" 2>/dev/null; then
  cp "$OUT/small.bin" "$ROOT/xdev.bin"
  t "mv across filesystems runs as a job" "$CS" mv /xdev.bin /mnt/
  t "  arrived intact" same "$OUT/small.bin" "$ROOT/mnt/xdev.bin"
  t "  source removed" test ! -e "$ROOT/xdev.bin"
  mkdir -p "$ROOT/xd" && cp "$OUT/small.bin" "$ROOT/xd/f.bin"
  t "mv directory across filesystems" "$CS" mv /xd /mnt/
  t "  directory arrived, source removed" bash -c "[ -f '$ROOT/mnt/xd/f.bin' ] && [ ! -e '$ROOT/xd' ]"
  umount "$ROOT/mnt"
else
  echo "SKIP cross-device move (cannot mount tmpfs here)"
fi

echo "== mtime is preserved"
touch -d @1620216000 "$OUT/small.bin"
t   "put keeps the local mtime" bash -c "'$CS' put -f '$OUT/small.bin' /mt.bin && [ \$(stat -c %Y '$ROOT/mt.bin') = 1620216000 ]"
t   "get keeps the remote mtime" bash -c "'$CS' get -f /mt.bin '$OUT/dl/mt.bin' && [ \$(stat -c %Y '$OUT/dl/mt.bin') = 1620216000 ]"
t   "server cp keeps the mtime" bash -c "'$CS' cp /mt.bin /mt2.bin && [ \$(stat -c %Y '$ROOT/mt2.bin') = 1620216000 ]"

echo "== sync"
mkdir -p "$OUT/proj/src" "$OUT/proj/data/raw" "$OUT/proj/.git" "$OUT/proj/empty"
echo a > "$OUT/proj/src/a.py"; echo b > "$OUT/proj/src/b.py"; head -c 200000 /dev/urandom > "$OUT/proj/data/raw/big.bin"
echo x > "$OUT/proj/data/x.txt"; echo cfg > "$OUT/proj/.git/config"; echo junk > "$OUT/proj/junk.pyc"
touch -d @1577836800 "$OUT/proj/data/x.txt"
t   "sync push" "$CS" sync "$OUT/proj" /proj --exclude '.git/' --exclude '*.pyc'
t   "  files identical" bash -c "diff <(cd '$OUT/proj' && find . -type f ! -path './.git/*' ! -name '*.pyc' | sort | xargs sha256sum) <(cd '$ROOT/proj' && find . -type f | sort | xargs sha256sum)"
t   "  excluded paths were not uploaded" bash -c "[ ! -e '$ROOT/proj/junk.pyc' ] && [ ! -e '$ROOT/proj/.git' ]"
t   "  empty directory was created" test -d "$ROOT/proj/empty"
t   "  mtime was preserved" bash -c "[ \$(stat -c %Y '$OUT/proj/src/a.py') = \$(stat -c %Y '$ROOT/proj/src/a.py') ]"
t   "second sync transfers nothing" bash -c "'$CS' sync '$OUT/proj' /proj --exclude '.git/' --exclude '*.pyc' | grep -q 'upload 0 file(s)'"
echo more >> "$OUT/proj/src/a.py"; echo new > "$OUT/proj/new.txt"; rm "$OUT/proj/src/b.py"
t   "sync sends only the changed + new files" bash -c "'$CS' sync '$OUT/proj' /proj --exclude '.git/' --exclude '*.pyc' | grep -q 'upload 2 file(s).*0 deleted'"
t   "  without --delete nothing is removed" test -f "$ROOT/proj/src/b.py"
t   "--delete -n only reports" bash -c "'$CS' sync -n --delete '$OUT/proj' /proj --exclude '.git/' --exclude '*.pyc' | grep -q '^- src/b.py' && test -f '$ROOT/proj/src/b.py'"
"$CS" mkdir /proj/olddir >/dev/null; "$CS" write /proj/olddir/f.txt --text x >/dev/null
t   "--delete removes extra files and directories" bash -c "'$CS' sync --delete '$OUT/proj' /proj --exclude '.git/' --exclude '*.pyc' && [ ! -e '$ROOT/proj/src/b.py' ] && [ ! -e '$ROOT/proj/olddir' ]"
t   "  but never the excluded paths' counterparts" test -f "$ROOT/proj/src/a.py"
"$CS" write /proj/data/x.txt --text remote-edit >/dev/null
t   "sync skips files that are newer on the server" bash -c "'$CS' sync '$OUT/proj' /proj --exclude '.git/' | grep -q 'destination is newer' && grep -q remote-edit '$ROOT/proj/data/x.txt'"
t   "--force overwrites them" bash -c "'$CS' sync --force '$OUT/proj' /proj --exclude '.git/' && grep -qx x '$ROOT/proj/data/x.txt'"
mkdir -p "$OUT/pulled"
t   "sync --pull" "$CS" sync --pull "$OUT/pulled" /proj
t   "  trees identical" bash -c "diff <(cd '$ROOT/proj' && find . -type f | sort | xargs sha256sum) <(cd '$OUT/pulled' && find . -type f | sort | xargs sha256sum)"
t   "  empty directory came along" test -d "$OUT/pulled/empty"
t   "  mtime was preserved" bash -c "[ \$(stat -c %Y '$ROOT/proj/src/a.py') = \$(stat -c %Y '$OUT/pulled/src/a.py') ]"
t   "second pull transfers nothing" bash -c "'$CS' sync --pull '$OUT/pulled' /proj | grep -q 'download 0 file(s)'"
echo local-extra > "$OUT/pulled/extra.txt"
t   "pull --delete removes local extras" bash -c "'$CS' sync --pull --delete '$OUT/pulled' /proj && [ ! -e '$OUT/pulled/extra.txt' ]"
tfm "sync of a missing remote dir (pull)" "no such directory" "$CS" sync --pull "$OUT/pulled2" /nope
tfm "sync refuses a file as source" "not a directory" "$CS" sync "$OUT/small.bin" /x

echo "== tail"
seq -f 'l%g' 1 20 | "$CS" write /log.txt >/dev/null
t   "tail shows the last 10 lines" bash -c "[ \$('$CS' tail /log.txt | wc -l) = 10 ] && [ \"\$('$CS' tail /log.txt | head -1)\" = l11 ]"
t   "tail -n 3" bash -c "[ \"\$('$CS' tail -n 3 /log.txt | tr '\n' ' ')\" = 'l18 l19 l20 ' ]"
tfm "tail of a missing file" "no such file" "$CS" tail /nope.log
"$CS" tail -f -n 2 /log.txt >"$OUT/tail.out" 2>"$OUT/tail.err" & TP=$!
sleep 2; printf 'appended-1\nappended-2\n' >> "$ROOT/log.txt"; sleep 2.5
printf 'fresh-start\n' > "$ROOT/log.txt"; sleep 2.5
kill $TP 2>/dev/null; wait $TP 2>/dev/null; TP=
t   "tail -f prints the initial lines" bash -c "grep -q l20 '$OUT/tail.out' && ! grep -q l18 '$OUT/tail.out'"
t   "tail -f follows appended lines" grep -q appended-2 "$OUT/tail.out"
t   "tail -f recovers from truncation" bash -c "grep -q fresh-start '$OUT/tail.out' && grep -q truncated '$OUT/tail.err'"

echo "== save / restore"
mkdir -p "$ROOT/work/sub/deep" "$ROOT/work/emptydir"
echo one > "$ROOT/work/a.txt"; echo two > "$ROOT/work/sub/b.txt"; head -c 300000 /dev/urandom > "$ROOT/work/sub/deep/c.bin"
touch -d @1620216000 "$ROOT/work/a.txt"
ln -s /etc "$ROOT/work/link"
tree_hashes "$ROOT/work" > "$OUT/work.hashes"
mkdir -p "$OUT/saves"
t   "save as tar.gz (default name)" "$CS" save /work -o "$OUT/saves/"
t   "  name carries a timestamp" bash -c "ls '$OUT/saves' | grep -Eq '^work-[0-9]{8}-[0-9]{6}\.tar\.gz$'"
t   "  archive lists the tree" bash -c "tar -tzf '$OUT'/saves/work-*.tar.gz | grep -q 'work/sub/deep/c.bin'"
t   "save as zip" "$CS" save /work -o "$OUT/saves/work.zip" --format zip
t   "  zip is valid and complete" python3 -c "
import zipfile,sys
z=zipfile.ZipFile('$OUT/saves/work.zip'); assert z.testzip() is None
n=z.namelist(); assert 'work/sub/deep/c.bin' in n and 'work/a.txt' in n, n
assert not any(x.rstrip('/').endswith('link') for x in n), n"
tfm "save refuses to overwrite" "already exists" "$CS" save /work -o "$OUT/saves/work.zip" --format zip
tfm "save rejects unknown formats" "unknown format" "$CS" save /work --format rar
echo nope > "$OUT/bad.txt"
tfm "restore rejects unsupported archives" "unsupported archive" "$CS" restore "$OUT/bad.txt"
"$CS" rm -r /work >/dev/null
t   "restore tar.gz" bash -c "'$CS' restore '$OUT'/saves/work-*.tar.gz /"
t   "  files identical to the saved state" bash -c "diff '$OUT/work.hashes' <(tree_hashes '$ROOT/work')" 
t   "  empty directory is back" test -d "$ROOT/work/emptydir"
t   "  symlink was not restored" test ! -e "$ROOT/work/link" -a ! -L "$ROOT/work/link"
t   "  mtime came back" bash -c "[ \$(stat -c %Y '$ROOT/work/a.txt') = 1620216000 ]"
t   "  staging area cleaned up" test ! -e "$ROOT/.cs-restore"
t   "restore zip into another place" bash -c "'$CS' restore '$OUT/saves/work.zip' /restored && diff <(cd '$OUT' && cat work.hashes | sed 's#  \./#  ./#') <(tree_hashes '$ROOT/restored/work')"

echo "== automatic reconnect (mock GitHub gist API)"
GH=ghp_testtoken1234567890; MPORT=18090; GLOG="$IT/gh.log"
python3 "$HERE/mockgh.py" $MPORT $GH "$GLOG" >"$IT/mock.log" 2>&1 & MOCK=$!
sleep 1
export CS_GITHUB_API="http://127.0.0.1:$MPORT"
CFG2="$IT/cfg2"
tfm "setup rejects a bad GitHub token" "rejected the token" env XDG_CONFIG_HOME="$CFG2" "$CS" setup --github-token wrong-token-value
env XDG_CONFIG_HOME="$CFG2" "$CS" setup --github-token $GH > "$OUT/setup.out" 2>&1
t   "setup creates a gist and prints the secrets" bash -c "grep -q 'CS_GIST_ID  *g1' '$OUT/setup.out' && grep -Eq 'CS_TOKEN  *[0-9a-f]{64}' '$OUT/setup.out'"
FIXED=$(sed -n 's/^ *CS_TOKEN  *//p' "$OUT/setup.out")
t   "  the secret gist was created as non-public" grep -q '"public": false' "$GLOG"
t   "  profile stores the gist but no stale address" bash -c "grep -q '\"gist_id\": \"g1\"' '$CFG2/cs/profile.json' && grep -q '\"url\": \"\"' '$CFG2/cs/profile.json'"
tfm "before any server runs, cs explains that it is stopped" "shut down" env XDG_CONFIG_HOME="$CFG2" "$CS" ls /
cat > "$IT/fake-cloudflared" <<'EOS'
#!/bin/sh
echo "INF |  https://fake-$$-abcd.trycloudflare.com  |" >&2
exec sleep 60
EOS
chmod +x "$IT/fake-cloudflared"
start_pub() { # $1 = port
  env CS_TOKEN=$FIXED CS_GIST_ID=g1 CS_GITHUB_TOKEN=$GH CS_SKIP_TUNNEL_CHECK=1 "$CS" serve --tunnel cloudflared --cloudflared "$IT/fake-cloudflared" --port "$1" --root "$ROOT" --platform generic >"$IT/pub$1.out" 2>"$IT/pub$1.err" &
  SRV2=$!
}
start_pub 18770
for i in $(seq 50); do grep -q '"state": "running"' "$GLOG" 2>/dev/null && break; sleep 0.2; done
t   "server published its tunnel address to the gist" bash -c "grep PATCH '$GLOG' | grep -q 'trycloudflare.com' && grep PATCH '$GLOG' | grep -q 'running'"
t   "  using the right GitHub token" bash -c "! grep -q '\"auth\": false' '$GLOG' || [ \$(grep -c '\"auth\": false' '$GLOG') = 1 ]"
t   "  the fixed token is NOT printed in the notebook output" bash -c "! grep -q '$FIXED' '$IT/pub18770.out' '$IT/pub18770.err' && grep -q '^ENDPOINT https://fake' '$IT/pub18770.out'"
# Point the gist at the reachable local address (the fake tunnel URL is not routable).
set_gist() { curl -s -X PATCH -H "Authorization: Bearer $GH" -d "{\"files\":{\"cs-endpoint.json\":{\"content\":$(python3 -c "import json,sys;print(json.dumps(json.dumps({'url':sys.argv[1],'state':sys.argv[2],'updated':$(date +%s),'platform':'colab','version':'x'})))" "$1" "$2")}}}" "$CS_GITHUB_API/gists/g1" >/dev/null; }
set_gist http://127.0.0.1:18770 running
t   "cs finds the server with no connect step" bash -c "XDG_CONFIG_HOME='$CFG2' '$CS' ls / | grep -q proj"
t   "  cs info reports the auto-connect status" bash -c "XDG_CONFIG_HOME='$CFG2' '$CS' info | grep -q 'address published'"
kill $SRV2; wait $SRV2 2>/dev/null; SRV2=
for i in $(seq 30); do grep PATCH "$GLOG" | tail -1 | grep -q stopped && break; sleep 0.2; done
t   "a clean shutdown marks the endpoint as stopped" bash -c "grep PATCH '$GLOG' | tail -1 | grep -q 'stopped'"
tfm "cs says so instead of timing out" "shut down" env XDG_CONFIG_HOME="$CFG2" "$CS" ls /
start_pub 18771
sleep 2
set_gist http://127.0.0.1:18771 running
t   "after a restart on a new address cs follows it" bash -c "XDG_CONFIG_HOME='$CFG2' '$CS' ls / | grep -q proj && grep -q 18771 '$CFG2/cs/profile.json'"
set_gist http://127.0.0.1:18999 running
tfm "a dead address is explained" "recycled|may have been" env XDG_CONFIG_HOME="$CFG2" "$CS" ls /
t   "manual connect still works and switches auto mode off" bash -c "XDG_CONFIG_HOME='$CFG2' '$CS' connect http://127.0.0.1:18771 --token $FIXED >/dev/null && ! grep -q gist_id '$CFG2/cs/profile.json'"
unset CS_GITHUB_API

echo
echo "passed: $P   failed: $F"
[ "$F" -eq 0 ]
