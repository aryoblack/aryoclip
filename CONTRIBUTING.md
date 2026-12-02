# Contributing to AryoClip

Terima kasih sudah tertarik berkontribusi pada **AryoClip** oleh **Aryo Coding**!

## Development Setup

1. Clone repository dan pasang dependency Node.js:
   ```bash
   npm install
   ```
2. Siapkan engine Python + FFmpeg + YuNet:
   - Windows: `powershell -ExecutionPolicy Bypass -File scripts/fetch-engine.ps1`
   - Linux/macOS: `bash scripts/fetch-engine.sh`
3. Jalankan mode developer:
   ```bash
   npm start
   ```

## Quality Checks

Sebelum membuat Pull Request, pastikan semua pemeriksaan lulus:
- Sinkronkan `backend/` ke `engine/backend/` jika menjalankan tes dengan `engine/python`.
- Jalankan tes Python: `test_security.py`, `test_fase1.py`, `test_fase2.py`, `test_fase3.py`, `test_fase6.py`, `test_format_contract.py`.
- Jalankan tes UI: `node --check ui/js/*.js` dan `node --test scripts/test_timeline_player.js`.

## Guidelines

- Pertahankan lisensi MIT dan atribusi original `creative273/klipku`.
- Jangan commit API key, cookie, atau kredensial ke repository.
- Gunakan Deep Teal (`#115E59` / `#14B8A6`) untuk elemen UI baru.
