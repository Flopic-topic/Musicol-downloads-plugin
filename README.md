# Musicol Downloads Plugin

Отдельный плагин загрузок для плеера Musicol (YouTube, SoundCloud, Яндекс.Музыка через `yt-dlp`).

## Почему отдельный репозиторий

Основной репозиторий Musicol публикуется как официальная сборка **без встроенного
загрузчика, `yt-dlp` и `ffmpeg`** — так чище с точки зрения авторских прав и DMCA.
Весь код загрузок и плагин вынесены сюда, пользователь ставит расширение сам.

## Установка (коротко)

1. Скачай `downloads-plugin.zip`.
2. Musicol → **Настройки → Система → Расширения** → **«Установить из папки или .zip»** → выбери zip.
3. Нажми **«Проверить»**, затем **«Скачивать через него»**.
4. В окне «Скачать трек» вставь ссылку или название и нажми «Скачать».

`yt-dlp.exe` и `ffmpeg` плагин найдёт или скачает сам при первой загрузке (с проверкой SHA-256).

## Сборка из исходников

```bash
cargo build --release
# готовый бинарник: target/release/downloader.exe
```

`downloader.exe` и `plugin.toml` должны лежать в одной папке (или собери zip этой папки).

## VPN

Если YouTube или SoundCloud не отвечают, включите системный VPN. Для режима «по
программам» добавьте в список:

- `Musicol.exe`
- `yt-dlp.exe`
- `ffmpeg.exe`
- `ffprobe.exe`
- `downloader.exe`

Если плагин установлен, `yt-dlp.exe` и `ffmpeg.exe` появятся рядом с ним после первой
загрузки.

## Предупреждение об ИИ

Почти всё в проекте — код, интерфейс, тексты и документация — сделано с помощью
искусственного интеллекта. Возможны баги, странности и недоделки: пользуйся с
осторожностью, делай резервные копии музыки и настроек. Сообщения о проблемах
приветствуются.

## Поддержать проект

- DonationAlerts: https://www.donationalerts.com/r/8flopic_topic8
- DonateX: https://donatex.gg/donate/ZimerRU

Криптовалюта:

- **TRON (TRC20):** `TKPmpnkdTdsBP6DDTVpnPNa7zYVkuXve1o`
- **GRAM (TONCOIN):** `UQAjYtMlg6jd9BkPUeZTaXmdiT-5Vcm8RDCk3VrdIAgNE_-Y`
- **BITCOIN (BTC):** `bc1qehhmvv85sk4y0zhppujrr4hjadrvs0k06cumqt`
- **ETHEREUM (ETH):** `0xEa8bF28178FF9D5e0a1AF86f5544CC6829ad9171`
