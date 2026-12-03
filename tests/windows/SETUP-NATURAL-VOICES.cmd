@echo off
echo AllAloud optional natural voice setup.
echo Install at least one Natural voice in Narrator settings.
echo Download the official v0.2.11 adapter for your architecture.
echo In its installer enable Narrator voices ONLY; disable Edge and Azure.
echo The adapter is third-party native code. Keep your usual reader available.
echo Nothing is installed automatically. Do not bypass security warnings.
start "" ms-settings:easeofaccess-narrator
start "" https://github.com/gexgd0419/NaturalVoiceSAPIAdapter/releases/tag/v0.2.11
pause
