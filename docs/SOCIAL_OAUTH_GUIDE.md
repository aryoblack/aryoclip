# Panduan Setup OAuth Social Publisher (TikTok & Facebook)

Panduan ini menjelaskan langkah konfigurasi aplikasi OAuth resmi untuk modul **Social Publisher** di AryoClip.

---

## 1. Redirect URI (Callback URL)

AryoClip menjalankan OAuth callback listener lokal pada port tetap **`38451`** (`oauth_callback_port` di tabel `publisher_settings`):

| Platform | Redirect URI (Exact Match) |
| --- | --- |
| **TikTok (Desktop)** | `http://127.0.0.1:38451/oauth/callback/tiktok` |
| **Facebook (Meta App)** | `http://127.0.0.1:38451/oauth/callback/facebook` |

> [!IMPORTANT]
> Pastikan URL di portal developer **persis sama** (termasuk `http://`, `127.0.0.1`, port `38451`, dan path `/oauth/callback/...`).

---

## 2. Setup TikTok Developer Portal

1. Buka [TikTok for Developers](https://developers.tiktok.com/) dan buat/pilih aplikasi Anda.
2. Upload icon aplikasi (`1024 × 1024 px`, PNG/JPG, maks 5 MB — tersedia di `build/icon-1024.png`).
3. Tambahkan produk **Login Kit**:
   - Pilih tab **Desktop**.
   - Masukkan **Redirect URI**:
     ```text
     http://127.0.0.1:38451/oauth/callback/tiktok
     ```
4. Tambahkan produk **Content Posting API**:
   - Aktifkan toggle **Direct Post** (wajib untuk scope `video.publish`).
   - **Verify domains** tidak diperlukan untuk upload video lokal, karena AryoClip menggunakan metode `FILE_UPLOAD` (`push_by_file`).
5. Pastikan scope yang aktif/diminta:
   - `user.info.basic`
   - `video.publish`
6. Salin **Client Key** dan **Client Secret** dari halaman aplikasi TikTok.

### Catatan Audit TikTok
- Sebelum aplikasi lulus **TikTok App Review / Audit**, TikTok membatasi Direct Post hanya untuk posting privat (`SELF_ONLY`).
- Di AryoClip, biarkan **TikTok App Audit Status** pada `Unaudited (Private SELF_ONLY only)` sampai aplikasi Anda resmi disetujui untuk publik.

---

## 3. Setup Meta / Facebook Developer Portal

1. Buka [Meta for Developers](https://developers.facebook.com/) dan buat/pilih aplikasi tipe **Business**.
2. Tambahkan produk **Facebook Login for Business**.
3. Pada **Valid OAuth Redirect URIs**, masukkan:
   ```text
   http://127.0.0.1:38451/oauth/callback/facebook
   ```
4. Scope yang digunakan AryoClip untuk Facebook Page (Feed Video & Reels):
   - `pages_show_list`
   - `pages_read_engagement`
   - `pages_manage_posts`
5. Salin **App ID** dan **App Secret** dari **App Settings → Basic**.

> [!NOTE]
> Meta Graph API tidak menyediakan endpoint resmi untuk mem-publish ke **profil pribadi Facebook** (`publish_actions` sudah dihapus). AryoClip hanya mendukung **Facebook Page** (Feed & Reels) dan menandai profil pribadi sebagai `NOT_SUPPORTED`.

---

## 4. Konfigurasi di AryoClip

1. Buka **Social Publisher → Publisher Settings**.
2. Pilih salah satu mode kredensial:
   - **OAuth Broker URL (Disarankan untuk distribusi)**: isi URL endpoint backend Anda yang melakukan pertukaran `authorization_code` agar `client_secret` tidak perlu disimpan di perangkat pengguna.
   - **BYO Developer App (Self-hosted / Testing)**: isi **Client ID / Key** dan **Client Secret** pada bagian **Facebook App** / **TikTok App**, lalu klik **Simpan Kredensial**.
     *(Disimpan aman di OS Credential Manager, tidak pernah di SQLite plaintext atau frontend JS.)*
3. Buka **Social Publisher → Accounts**, lalu klik **Connect Facebook Page** atau **Connect TikTok Creator** dan selesaikan otorisasi di browser.
