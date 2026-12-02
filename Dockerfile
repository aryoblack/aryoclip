FROM denoland/deno:bin-2.9.8 AS deno
FROM python:3.11-slim-bookworm

LABEL org.opencontainers.image.title="AryoClip" \
      org.opencontainers.image.description="AryoClip — AI-Powered Video Clipping Studio by Aryo Coding" \
      org.opencontainers.image.licenses="MIT"

ENV PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1 \
    ARYOCLIP_ENGINE=/app/engine ARYOCLIP_DATA=/data ARYOCLIP_OUTPUT=/data/output \
    KLIPKU_ENGINE=/app/engine KLIPKU_DATA=/data KLIPKU_OUTPUT=/data/output
WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl ffmpeg fonts-dejavu-core libgomp1 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=deno /deno /app/engine/bin/deno
RUN ln -s /usr/bin/ffmpeg /usr/bin/ffprobe /app/engine/bin/

COPY backend/requirements.txt /tmp/requirements.txt
RUN pip install --no-cache-dir -r /tmp/requirements.txt yt-dlp-ejs

COPY ui/fonts /app/engine/fonts
RUN mkdir -p engine/models \
    && curl -fsSL --retry 3 https://media.githubusercontent.com/media/opencv/opencv_zoo/main/models/face_detection_yunet/face_detection_yunet_2023mar.onnx \
      -o engine/models/face_detection_yunet_2023mar.onnx \
    && test "$(wc -c < engine/models/face_detection_yunet_2023mar.onnx)" -gt 100000 \
    && for font in poppins/Poppins-ExtraBold.ttf anton/Anton-Regular.ttf bebasneue/BebasNeue-Regular.ttf archivoblack/ArchivoBlack-Regular.ttf; do \
      curl -fsSL --retry 3 "https://raw.githubusercontent.com/google/fonts/main/ofl/$font" \
        -o "engine/fonts/${font##*/}" || exit 1; \
    done \
    && useradd --create-home --uid 10001 aryoclip \
    && install -d -o aryoclip -g aryoclip /data

COPY backend /app/backend
COPY ui /app/ui
WORKDIR /app/backend
USER aryoclip
EXPOSE 8765
HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 \
  CMD curl -fsS http://127.0.0.1:8765/web-info >/dev/null || exit 1
CMD ["uvicorn", "web:app", "--host", "0.0.0.0", "--port", "8765", "--no-access-log"]
