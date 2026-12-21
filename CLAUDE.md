# CLAUDE.md

@AGENTS.md

Semua aturan proyek ada di AGENTS.md (diimpor di atas). File ini hanya berisi tambahan khusus Claude Code.

## Khusus Claude Code
- Awal sesi: jalankan Protokol Skill (AGENTS.md §7). Cek skill aktif via daftar skill/plugin; baca SKILL.md `caveman` dan `ponytail`; konfirmasi mode.
- Perintah skill yang mungkin tersedia: `/ponytail`, `/ponytail-review`, `/ponytail-audit`, `/ponytail-debt`, `/ponytail-gain`, `/ponytail-help`, dan varian `caveman-*`. Verifikasi yang benar-benar terpasang dengan `/ponytail-help` dan `/help`; jangan mengasumsikan.
- Pergantian mode lewat perintah kadang tidak tercatat di Claude Code. Setelah ganti mode, tanyakan mode aktif ke diri sendiri dari SKILL.md/keluaran skill, lalu catat di log sesi.
- Skill review tersedia: `/ponytail-review`, `/caveman-review`, dan agen `caveman:cavecrew-reviewer`. Delegasi pekerjaan bulk ke agy lewat agen `antigravity:antigravity-delegate`, lalu verifikasi sendiri hasilnya (jalankan test, cek URL).
- Untuk tugas besar atau multi-file, gunakan plan mode lebih dulu; minta persetujuan manusia sebelum implementasi.
- Subagent: untuk coding dan tugas repetitif (delegasi Sonnet di bawah), riset library, atau penulisan test. Beri konteks lengkap karena subagent mulai dari nol.
- Jangan membaca seluruh repo. Mulai dari SPEC.md modul terkait.
- Data uji di `data/` (AGENTS.md §9): jangan dibaca ke konteks; jalankan tes dengan `RUSTATION_REQUIRE_DATA=1`.
- Delegasi coding: `Agent` dengan `model: "sonnet"`, `effort: "medium"`, brief lengkap (SPEC, berkas, test, definisi selesai), larang tulis git. Opus membaca diff, menjalankan gerbang (AGENTS.md §9), commit, dan membuka PR.
- Review silang per PR dijalankan Claude sendiri lewat agy, read-only (PowerShell): `Get-Content prompt.txt -Raw | agy-delegate --model "Gemini 4 Hydrogen (High)" --timeout 20m --dir <folder kosong> -`, prompt diawali "Do not run any command or tool" lalu diff atau berkasnya. Rekonsiliasi temuan terhadap kode; Claude yang memutuskan.
- Fallback bila kuota Gemini habis (agy gagal karena kuota/rate limit): pakai Codex CLI model `gpt-6-luna`, untuk review silang maupun delegasi bulk. Catat di log sesi bahwa fallback dipakai.
  - Review silang (read-only, PowerShell): `Get-Content prompt.txt -Raw | codex exec -m gpt-6-luna --sandbox read-only --skip-git-repo-check -C <folder kosong> -`, aturan prompt sama seperti agy.
  - Delegasi bulk: `Get-Content brief.txt -Raw | codex exec -m gpt-6-luna --sandbox workspace-write -C <folder kerja> -`, larang tulis git di brief, lalu verifikasi sendiri hasilnya.
  - Bila Codex juga gagal, laporkan ke pemilik; jangan lewati review diam-diam.
- CI: jangan polling. Cek sekali dengan `gh pr view <n> --json statusCheckRollup`; bila belum selesai, laporkan dan tunggu pemilik.
- Uji di jendela asli Windows: jalankan biner uji dengan `APPDATA` dan `LOCALAPPDATA` sementara di scratchpad, bukan data pemilik. Jangan sentuh dialog Open/Save OS.