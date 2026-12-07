# Panduan Setup YouTube Auto-Upload (Google OAuth 2.0)

Panduan ini menjelaskan cara mendapatkan **Client ID** dan **Client Secret** bertipe **Desktop App** dari Google Cloud Console untuk mengaktifkan fitur **YouTube Auto-Upload** dan **Performa YouTube** di **AryoClip**.

---

## 1. Buat Project & Aktifkan YouTube Data API v3

1. Buka Google Cloud Console:  
   https://console.cloud.google.com/
2. Buat project baru (misal: `AryoClip Studio`) atau pilih project yang sudah ada.
3. Buka halaman **YouTube Data API v3** lalu klik **Enable**:  
   https://console.cloud.google.com/apis/library/youtube.googleapis.com

---

## 2. Atur OAuth Consent Screen

1. Buka halaman **OAuth consent screen**:  
   https://console.cloud.google.com/apis/credentials/consent
2. Pilih User Type **External** → klik **Create**.
3. Isi informasi dasar:
   - **App name:** `AryoClip`
   - **User support email:** email Google Anda
   - **Developer contact information:** email Google Anda
4. Pada bagian **Scopes** (opsional saat Testing), atau biarkan default lalu lanjutkan.
5. Pada bagian **Audience / Test users** *(wajib jika status masih Testing)*:
   - Klik **+ Add Users**
   - Masukkan alamat email Google/YouTube yang akan digunakan untuk upload video (maksimal 100 akun pada mode Testing).

---

## 3. Buat OAuth Client ID (Desktop App)

1. Buka halaman **Credentials**:  
   https://console.cloud.google.com/apis/credentials
2. Klik **+ Create Credentials** → **OAuth client ID**.
3. Pada **Application type**, pilih **Desktop app**.
4. Beri nama (misal: `AryoClip Desktop`) lalu klik **Create**.
5. Salin **Client ID** dan **Client Secret** yang ditampilkan.

---

## 4. Hubungkan di AryoClip

1. Buka aplikasi **AryoClip** → masuk ke menu **Pengaturan**.
2. Gulir ke panel **YouTube Auto-Upload (OAuth 2.0)**.
3. Tempel **Client ID** dan **Client Secret**, lalu klik **Simpan OAuth**.
4. Klik **Hubungkan YouTube**, login dengan akun Google yang sudah didaftarkan di *Test users*, lalu pilih channel YouTube Anda.
5. Setelah berhasil, tombol **Upload YouTube** di setiap klip yang selesai dirender siap digunakan.

---

## Catatan Penting
- **Keamanan Kredensial:** `Client ID`, `Client Secret`, dan token OAuth disimpan secara lokal di komputer Anda (`%APPDATA%\AryoClip\youtube_oauth.json`) dan tidak pernah dikirim ke server pihak ketiga selain Google OAuth/YouTube API resmi.
- **Custom Thumbnail:** YouTube mewajibkan channel sudah terverifikasi nomor HP agar custom thumbnail dapat dipasang otomatis melalui API (`thumbnails/set`). Jika belum terverifikasi, video tetap berhasil diupload tanpa gagal.
- **Mode Private oleh Google:** Jika aplikasi OAuth belum melalui proses verifikasi publik Google (*Unverified App*), video yang diupload lewat API mungkin dikunci ke mode `Private` oleh YouTube sampai Anda mengubahnya di YouTube Studio atau memverifikasi aplikasi.
