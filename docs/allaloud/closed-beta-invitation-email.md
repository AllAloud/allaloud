# AllAloud Closed-Beta Invitation Email Drafts (English, Hebrew, Russian)

> [!CAUTION]
> **DRAFT FOR OWNER REVIEW ONLY — DO NOT SEND, PUBLISH, OR ADD TESTERS WITHOUT OWNER APPROVAL.**
>
> **Private Download Hosting Decision Required Before Sending:**
> The `AllAloud/allaloud` GitHub repository is **public** (`isPrivate: false`), so publishing a GitHub Release would make the packages publicly downloadable (prohibited without explicit owner approval). Meanwhile, verified HTTP checks (`curl -sI`) confirm that GitHub Actions artifact links from 7/7 green CI run [`52878912839`](https://github.com/AllAloud/allaloud/actions/runs/52878912839) return `307 -> 404` on web URLs and `401 Unauthorized` on API URLs without a GitHub account login, and GitHub Draft Releases require repository write access.
>
> All three freshly verified `--release` archives (zero legacy `okur` names) are staged locally in `dist/closed-beta-76f8c68c/` (with fallbacks `dist/closed-beta-8b5ff334/` and `dist/closed-beta-6c11e3d4/` retained) and archived in CI run `52878912839` (30-day retention). Before emailing invited testers, upload those three files (plus `RELEASE-PACKAGES-SHA256SUMS.txt` and `closed-beta-onboarding-guide.{txt,html}`) to one of the two smallest private hosting options and paste the resulting private URLs into the three `[PRIVATE_LINK_*]` slots below:
> - **Option A (Simplest, zero infra)**: Upload `dist/closed-beta-76f8c68c/*` to a private **Google Drive / iCloud Drive / OneDrive** folder shared *view-only* by invited tester email addresses (or unlisted view-only link with password/expiry).
> - **Option B (Direct curl/browser HTTPS)**: Upload `dist/closed-beta-76f8c68c/*` to a private **Cloudflare R2 or S3** bucket and generate 14-day presigned HTTPS `GET` URLs per file.

---

## Verified Build & Package Inventory (Commit `76f8c68cdcdbac437f5a16a40769de2aeaa44e0e`)

- **Source commit**: `76f8c68cdcdbac437f5a16a40769de2aeaa44e0e` (branch `integration/xa11y-upstream`)
- **Same-commit hosted CI (7/7 green)**: https://github.com/AllAloud/allaloud/actions/runs/52878912839
- **Private Distribution Manifest**: [closed-beta-private-distribution-manifest.md](closed-beta-private-distribution-manifest.md)
- **Onboarding Guide (Markdown / HTML / Plain Text)**:
  - Markdown: https://github.com/AllAloud/allaloud/blob/76f8c68cdcdbac437f5a16a40769de2aeaa44e0e/docs/allaloud/closed-beta-onboarding-guide.md
  - Plain text (also bundled inside every archive as `ONBOARDING-GUIDE.txt`): https://github.com/AllAloud/allaloud/blob/76f8c68cdcdbac437f5a16a40769de2aeaa44e0e/docs/allaloud/closed-beta-onboarding-guide.txt
  - Accessible HTML: https://github.com/AllAloud/allaloud/blob/76f8c68cdcdbac437f5a16a40769de2aeaa44e0e/docs/allaloud/closed-beta-onboarding-guide.html

| Target | Archive Filename | Size | Inner Archive SHA-256 | Owner-Only CI Artifact Reference (Requires GitHub Login) | Signing Status |
|---|---|---|---|---|---|
| macOS Apple Silicon (ARM64) | `AllAloud-macos-private-beta-arm64-release.zip` (`AllAloud.app`) | 3.7 MB | `1b7addbe9ff2dd0b554273d9b85e1e48e465d0d07100f5a1fc57f60c2af2de68` | Artifact `18294533372` (`sha256:1565d212...`) | Ad-hoc signed (not Developer ID signed or notarized) |
| Windows 11/10 (x64 — most PCs) | `AllAloud-windows-private-beta-x64-release.zip` (`AllAloud.exe` + `AllAloudUI.exe`) | 5.5 MB | `fd1d930133dfabe9f2c128d95d4e7d59f82510c5594aa544aece4e197cf94460` | Artifact `18293754346` (`sha256:60782667...`) | Unsigned portable ZIP (hosted x64 tested; physical x64 hardware pending) |
| Windows 11 (ARM64 — Copilot+/Parallels/Surface ARM) | `AllAloud-windows-private-beta-arm64-release.zip` (`AllAloud.exe` + `AllAloudUI.exe`) | 5.2 MB | `650c8e36718dc370abe92eaea7d58c6483a88e292c4e36cafd0b91dfa3b07b1e` | Artifact `18295310112` (`sha256:a65f20d5...`) | Unsigned portable ZIP (natively verified in Windows 11 ARM64 VM) |

---

## 1. English Draft

**Subject:** Invitation to the AllAloud Screen Reader Closed Beta (macOS & Windows)

Hi everyone,

Thank you for volunteering to help test **AllAloud**, an open-source, offline-first, fast screen reader we are building in Rust for macOS and Windows.

We are building AllAloud because everyday screen readers should be responsive, private by default (no accounts, cloud voice uploads, or telemetry), comfortable to navigate with familiar keyboard shortcuts, and genuinely great with multilingual speech (English, Hebrew, and Russian).

### Important note before you try it
This is an **early, limited closed beta** — it is **not** a replacement for VoiceOver, NVDA, or JAWS yet.
- **Keep your existing screen reader installed and ready at all times.**
- AllAloud always starts **strictly Off** when you open its Control Center. Nothing speaks or intercepts keys until you explicitly press **Start AllAloud Session**.
- You can stop immediately at any moment with **Stop Session** or the independent **Emergency Stop** shortcut (`Ctrl+Shift+Cmd+Esc` on macOS, `Ctrl+Alt+Shift+Esc` or `Insert+Shift+Esc` on Windows).
- Passwords, macOS Secure Input, and Windows UAC/secure desktops stay strictly silent and fail open to ordinary typing.
- Because these closed-beta builds are unsigned / ad-hoc signed portable ZIPs (no installer, no admin rights, no startup tasks), macOS Gatekeeper or Windows SmartScreen may show a warning on first launch. If you previously tried an earlier preview on macOS, macOS may ask for a one-time Accessibility / Input Monitoring re-authorization because the helper executable was renamed to `allaloud-macos-ui`.

### What works today (and what to try)
- Native Control Center (`AllAloud.app` on macOS; `AllAloud.exe` + `AllAloudUI.exe` on Windows) with voice selection, rate/volume, typing echo, **Test Voice**, and an in-app **Command Reference**.
- Native desktop navigation: menus, Finder / File Explorer, application windows, dialogs, TextEdit / Notepad editing with typing echo, line/word/paragraph/selection reading, and Say All (instant `Control` interrupt).
- Object Review cursor (moving independently of system focus across parent, child, and sibling controls, and semantically activating reviewed buttons/controls).
- Web browsing in **Google Chrome** (macOS) and **Microsoft Edge** (Windows): Browse vs. Forms mode, **Elements List** (`Ctrl+Shift+Cmd+E` on macOS, `Insert+F7/F6/F5` on Windows), **Virtual Find in Page** in English/Hebrew/Russian (`Ctrl+Shift+Cmd+F`, `Insert+Ctrl+F`), **semantic Table cell navigation** (headers, merged spans, row/column edges), headings (`H`, `1–6`), links (`U`/`V`), landmarks (`R`/`Q`), forms (`F`/`E`/`B`), lists (`L`), live regions, and modal dialog focus restoration.
- Pause / Resume reading (`Ctrl+Shift+Cmd+M` on macOS, `Insert+Shift+P` on Windows) and privacy-safe clipboard action cues (`Copied`/`Cut`/`Pasted`/`Selected all`/`Undone`, strictly silent on passwords and never reading clipboard contents).
- Offline multilingual voice routing for **English, Hebrew, and Russian** using your OS's installed local voices.
- *Known gaps in this build*: Live Safari testing on macOS is still experimental (please test Chrome first), complex rich web apps (Google Docs/Sheets), elevated/secure desktops, Braille displays, and Wayland on Linux are not supported in this closed beta.

### Choose your download (Build `76f8c68c`)
*(Each portable ZIP includes `READ-ME-FIRST.txt`, `ONBOARDING-GUIDE.txt`, `BUILD.json`, `SHA256SUMS`, and licenses.)*

- **Mac with Apple Silicon (M1 / M2 / M3 / M4):**
  Download: `[PRIVATE_LINK_MACOS_ARM64]`
  File: `AllAloud-macos-private-beta-arm64-release.zip` (3.7 MB)
  SHA-256: `1b7addbe9ff2dd0b554273d9b85e1e48e465d0d07100f5a1fc57f60c2af2de68`
- **Windows PC (standard x64 — most Intel/AMD laptops and desktops):**
  Download: `[PRIVATE_LINK_WINDOWS_X64]`
  File: `AllAloud-windows-private-beta-x64-release.zip` (5.5 MB)
  SHA-256: `fd1d930133dfabe9f2c128d95d4e7d59f82510c5594aa544aece4e197cf94460`
- **Windows on ARM64 (Surface Pro ARM / Copilot+ PC / Parallels on Apple Silicon):**
  Download: `[PRIVATE_LINK_WINDOWS_ARM64]`
  File: `AllAloud-windows-private-beta-arm64-release.zip` (5.2 MB)
  SHA-256: `650c8e36718dc370abe92eaea7d58c6483a88e292c4e36cafd0b91dfa3b07b1e`

### Getting started & 10–15 minute test guide
The step-by-step screen-reader-friendly onboarding guide (including setup, verified keyboard shortcuts, a 10–15 minute guided test walk, and how to cleanly delete AllAloud) is bundled inside each ZIP as `ONBOARDING-GUIDE.txt` and is also online here:
- Onboarding Guide (Markdown): https://github.com/AllAloud/allaloud/blob/76f8c68cdcdbac437f5a16a40769de2aeaa44e0e/docs/allaloud/closed-beta-onboarding-guide.md
- Onboarding Guide (Plain Text): https://github.com/AllAloud/allaloud/blob/76f8c68cdcdbac437f5a16a40769de2aeaa44e0e/docs/allaloud/closed-beta-onboarding-guide.txt

### How to send feedback
Just reply to this email (or use the short bug-report template at the bottom of `ONBOARDING-GUIDE.txt`) with your OS, architecture, build ID (`76f8c68c`), what you did, what you expected, and what actually happened. **Please never send passwords, private messages, or sensitive web page content.**

Thank you so much for your time, honesty, and help making AllAloud genuinely useful!

Warm regards,
[Owner Name]
AllAloud Project

---

## 2. Hebrew Draft (עברית)

**נושא:** הזמנה לבטא הסגורה של קורא המסך AllAloud (ל-macOS ול-Windows)

שלום לכולם,

תודה רבה שהתנדבתם לעזור בבדיקה של **AllAloud** — קורא מסך חופשי בקוד פתוח, מהיר ועובד באופן מקומי לחלוטין (Offline-first), שאנחנו בונים ב-Rust עבור macOS ו-Windows.

המטרה שלנו ב-AllAloud היא ליצור קורא מסך יומיומי שמגיב מיד, שומר על פרטיות מלאה כברירת מחדל (ללא חשבונות, ללא שליחת טקסט לענן וללא טלמטריה), תומך בקיצורי מקלדת מוכרים, ומטפל בצורה טבעית בקריאה רב-לשונית (עברית, אנגלית ורוסית).

### הערות בטיחות חשובות לפני שמתחילים
זוהי **גרסת בטא סגורה ומוגבלת** — היא עדיין **אינה** מחליפה את VoiceOver, NVDA או JAWS.
- **השאירו את קורא המסך הקבוע שלכם מותקן וזמין בכל עת.**
- AllAloud נפתח תמיד במצב **כבוי לחלוטין (Off)** בברירת מחדל. לא מתחילה שום הקראה או לכידת מקשים עד שתלחצו במפורש על **Start AllAloud Session**.
- בכל רגע ניתן לעצור מיידית באמצעות **Stop Session** או קיצור **עצירת החירום (Emergency Stop)**: `Ctrl+Shift+Cmd+Esc` ב-macOS, או `Ctrl+Alt+Shift+Esc` / `Insert+Shift+Esc` ב-Windows.
- שדות סיסמה, מצב Secure Input ב-macOS ומסכי UAC/אבטחה ב-Windows נשארים שקטים לחלוטין ומאפשרים הקלדה רגילה.
- מאחר שמדובר בקבצי ZIP ניידים שאינם חתומים מסחרית (ללא התקנה במערכת, ללא הרשאות מנהל וללא הפעלה אוטומטית), macOS Gatekeeper או Windows SmartScreen עשויים להציג אזהרה בהפעלה הראשונה. אם ניסיתם גרסת תצוגה מוקדמת יותר ב-macOS, ייתכן שהמערכת תבקש אישור נגישות חד-פעמי מחדש משום ששם הקובץ הפנימי עודכן ל-`allaloud-macos-ui`.

### מה עובד היום (ומה כדאי לבדוק)
- מרכז בקרה מקומי (`AllAloud.app` ב-macOS; `AllAloud.exe` ו-`AllAloudUI.exe` ב-Windows) עם בחירת קולות מקומיים, קצב/עוצמה, הד הקלדה (Typing Echo), כפתור **Test Voice**, ומסך **Command Reference** בתוך האפליקציה.
- ניווט בשולחן העבודה: תפריטים, Finder / סייר הקבצים, חלונות ודיאלוגים, עריכה ב-TextEdit / Notepad (הד הקלדה, קריאת שורות/מילים/פסקאות/בחירה ו-Say All עם עצירה מיידית במקש `Control`).
- סמן סקירת אובייקטים (Object Review) הנפרד ממוקד המערכת — מעבר להורה, ילד ואחים והפעלה סמנטית של כפתורים ופקדים.
- גלישה באינטרנט ב-**Google Chrome** (macOS) וב-**Microsoft Edge** (Windows): מצב Browse מול Forms, כותרות (`H`, `1–6`), קישורים (`U`/`V`), אזורי דף (`R`/`Q`), טפסים (`F`/`E`/`B`), טבלאות (`T`), רשימות (`L`), אזורי עדכון חיים (Live Regions) ושחזור מוקד בסגירת חלונות מודאליים.
- ניתוב קול אוטומטי לעברית, אנגלית ורוסית בעזרת הקולות המקומיים המותקנים במחשב.
- *מגבלות ידועות בגרסה זו*: תמיכה ב-Safari עדיין ניסיונית (מומלץ להתחיל ב-Chrome), ואפליקציות רשת כבדות (כמו Google Docs), חלונות מנהל (Elevated/UAC), צגי ברייל ו-Wayland בלינוקס אינם נתמכים בבטא זו.

### בחרו את ההורדה המתאימה למחשב שלכם (גרסה `76f8c68c`)
*(כל קובץ ZIP כולל את `READ-ME-FIRST.txt`, המדריך `ONBOARDING-GUIDE.txt`, `BUILD.json`, `SHA256SUMS` ורישיונות.)*

- **מחשב Mac עם מעבד Apple Silicon (M1 / M2 / M3 / M4):**
  קישור הורדה: `[PRIVATE_LINK_MACOS_ARM64]`
  קובץ: `AllAloud-macos-private-beta-arm64-release.zip` (3.7 MB)
  SHA-256: `1b7addbe9ff2dd0b554273d9b85e1e48e465d0d07100f5a1fc57f60c2af2de68`
- **מחשב Windows רגיל (x64 — רוב מחשבי Intel/AMD):**
  קישור הורדה: `[PRIVATE_LINK_WINDOWS_X64]`
  קובץ: `AllAloud-windows-private-beta-x64-release.zip` (5.5 MB)
  SHA-256: `fd1d930133dfabe9f2c128d95d4e7d59f82510c5594aa544aece4e197cf94460`
- **מחשב Windows על ARM64 (Surface ARM / Copilot+ PC / Parallels ב-Mac):**
  קישור הורדה: `[PRIVATE_LINK_WINDOWS_ARM64]`
  קובץ: `AllAloud-windows-private-beta-arm64-release.zip` (5.2 MB)
  SHA-256: `650c8e36718dc370abe92eaea7d58c6483a88e292c4e36cafd0b91dfa3b07b1e`

### מדריך התחלה מהירה ובדיקה של 10–15 דקות
המדריך המלא (המותאם לקוראי מסך, כולל הגדרת הרשאות, רשימת הקיצורים המאומתים, מסלול בדיקה קצר של 10–15 דקות והסרה נקייה) מצורף בתוך כל ארכיון בשם `ONBOARDING-GUIDE.txt`, וזמין גם כאן:
- מדריך (Markdown): https://github.com/AllAloud/allaloud/blob/76f8c68cdcdbac437f5a16a40769de2aeaa44e0e/docs/allaloud/closed-beta-onboarding-guide.md
- מדריך (טקסט רגיל): https://github.com/AllAloud/allaloud/blob/76f8c68cdcdbac437f5a16a40769de2aeaa44e0e/docs/allaloud/closed-beta-onboarding-guide.txt

### איך לשלוח משוב ודיווחי באגים
פשוט השיבו למייל זה (או השתמשו בתבנית הקצרה בסוף `ONBOARDING-GUIDE.txt`) עם מערכת ההפעלה, הארכיטקטורה, מזהה הגרסה (`76f8c68c`), מה ניסיתם לעשות, מה ציפיתם שיקרה ומה קרה בפועל. **אנא לעולם אל תשלחו סיסמאות, הודעות פרטיות או תוכן רגיש.**

תודה גדולה על הזמן, הכנות והשותפות!

בברכה,
[שם הבעלים]
צוות AllAloud

---

## 3. Russian Draft (Русский)

**Тема:** Приглашение в закрытое бета-тестирование программы экранного доступа AllAloud (macOS и Windows)

Здравствуйте!

Спасибо, что согласились помочь с тестированием **AllAloud** — быстрой программы экранного доступа с открытым исходным кодом, работающей полностью локально (offline-first), которую мы разрабатываем на Rust для macOS и Windows.

Мы создаём AllAloud, чтобы повседневная программа экранного доступа была отзывчивой, приватной по умолчанию (без учётных записей, облачной отправки текста и телеметрии), удобной в управлении привычными горячими клавишами и качественно работала с многоязычным синтезом речи (русский, английский и иврит).

### Важно знать перед запуском
Это **ранняя ограниченная закрытая бета-версия** — она пока **не** заменяет VoiceOver, NVDA или JAWS.
- **Оставьте вашу основную программу экранного доступа установленной и готовой к работе.**
- AllAloud всегда запускается **строго в выключенном состоянии (Off)**. Озвучивание и перехват команд начинаются только после явного нажатия **Start AllAloud Session**.
- В любой момент можно мгновенно остановить чтение кнопкой **Stop Session** или независимой комбинацией **Emergency Stop**: `Ctrl+Shift+Cmd+Esc` в macOS, `Ctrl+Alt+Shift+Esc` или `Insert+Shift+Esc` в Windows.
- Поля паролей, режим Secure Input в macOS и защищённые экраны UAC в Windows остаются строго без озвучивания и с обычным вводом.
- Так как это переносимые ZIP-архивы без коммерческой цифровой подписи (без установщика, прав администратора и автозапуска), macOS Gatekeeper или Windows SmartScreen могут показать предупреждение при первом запуске. Если вы запускали более ранний превью-билд на macOS, система может один раз повторно запросить разрешение Accessibility / Input Monitoring из-за переименования вспомогательного модуля в `allaloud-macos-ui`.

### Что работает сейчас (и что стоит проверить)
- Нативный Центр управления (`AllAloud.app` на macOS; `AllAloud.exe` и `AllAloudUI.exe` на Windows) с выбором локальных голосов, скоростью/громкостью, эхом ввода, кнопкой **Test Voice** и встроенной справкой **Command Reference**.
- Навигация по ОС: меню, Finder / Проводник, окна, диалоги, редактирование в TextEdit / Блокноте (эхо ввода, чтение строк/слов/абзацев/выделения и «Читать всё» с мгновенной остановкой клавишей `Control`).
- Курсор обзора объектов (Object Review) отдельно от системного фокуса — переход к родителю, дочерним и соседним элементам, а также семантическая активация выбранных кнопок и элементов.
- Работа в вебе в **Google Chrome** (macOS) и **Microsoft Edge** (Windows): режимы Browse и Forms, заголовки (`H`, `1–6`), ссылки (`U`/`V`), ориентиры (`R`/`Q`), формы (`F`/`E`/`B`), таблицы (`T`), списки (`L`), live-области и возврат фокуса после закрытия модальных окон.
- Локальная маршрутизация речи для **русского, английского и иврита** с использованием установленных в системе голосов.
- *Известные ограничения этой сборки*: поддержка Safari на macOS пока экспериментальна (начните с Chrome); сложные веб-редакторы (Google Docs/Sheets), окна с правами администратора/UAC, брайлевские дисплеи и Wayland в Linux в этой бете не поддерживаются.

### Выберите архив для вашей системы (сборка `76f8c68c`)
*(В каждый ZIP включены `READ-ME-FIRST.txt`, `ONBOARDING-GUIDE.txt`, `BUILD.json`, `SHA256SUMS` и лицензии.)*

- **Mac с процессором Apple Silicon (M1 / M2 / M3 / M4):**
  Ссылка: `[PRIVATE_LINK_MACOS_ARM64]`
  Файл: `AllAloud-macos-private-beta-arm64-release.zip` (3.7 МБ)
  SHA-256: `1b7addbe9ff2dd0b554273d9b85e1e48e465d0d07100f5a1fc57f60c2af2de68`
- **ПК с Windows (обычный x64 — большинство ноутбуков и ПК на Intel/AMD):**
  Ссылка: `[PRIVATE_LINK_WINDOWS_X64]`
  Файл: `AllAloud-windows-private-beta-x64-release.zip` (5.5 МБ)
  SHA-256: `fd1d930133dfabe9f2c128d95d4e7d59f82510c5594aa544aece4e197cf94460`
- **Windows на ARM64 (Surface ARM / Copilot+ PC / Parallels на Apple Silicon):**
  Ссылка: `[PRIVATE_LINK_WINDOWS_ARM64]`
  Файл: `AllAloud-windows-private-beta-arm64-release.zip` (5.2 МБ)
  SHA-256: `650c8e36718dc370abe92eaea7d58c6483a88e292c4e36cafd0b91dfa3b07b1e`

### Руководство и 10–15-минутный сценарий проверки
Пошаговое руководство, удобное для чтения с экрана (настройка разрешений, проверенные горячие клавиши, сценарий проверки на 10–15 минут и чистое удаление), находится в каждом архиве в файле `ONBOARDING-GUIDE.txt`, а также доступно онлайн:
- Руководство (Markdown): https://github.com/AllAloud/allaloud/blob/76f8c68cdcdbac437f5a16a40769de2aeaa44e0e/docs/allaloud/closed-beta-onboarding-guide.md
- Руководство (обычный текст): https://github.com/AllAloud/allaloud/blob/76f8c68cdcdbac437f5a16a40769de2aeaa44e0e/docs/allaloud/closed-beta-onboarding-guide.txt

### Как отправить отзыв
Просто ответьте на это письмо (или используйте короткий шаблон из конца `ONBOARDING-GUIDE.txt`), указав ОС, архитектуру, номер сборки (`76f8c68c`), ваши действия, ожидаемый и фактический результат. **Пожалуйста, никогда не отправляйте пароли, личные сообщения или конфиденциальное содержимое веб-страниц.**

Большое спасибо за помощь и честную обратную связь!

С уважением,
[Имя владельца]
Проект AllAloud
