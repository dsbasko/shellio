---
worth: maybe
where: scripts/e2e/single-instance.sh
added: 2026-11-30
---
# `stop_profile` в конце пункта `start-folder` не останавливает владельца: каталога `cleanup/` ещё нет

`stop_profile` (`scripts/e2e/single-instance.sh:695`) пишет вывод `hello` в `$run/cleanup/hello-<профиль>` (`:699`), а каталог `$run/cleanup` создаёт только итоговая `cleanup()` (`:741`).
Пункт `start-folder` вызывает `stop_profile` в конце пункта (`:1309`, `:1330`), до итоговой уборки: перенаправление в `ctl` (`:337`) падает с `No such file or directory`, `hello` не проходит, цикл крутится весь срок `OWNER_START_S` (20 с, 143 попытки) и кончается строкой «блокировку профиля … держат, а hello нет — PID не сверить».
Владельца пункта останавливает итоговая уборка, а не конец пункта, как обещает `AGENTS.md` («владелец пункта останавливается в конце пункта»); прогон теряет 20 с.

Наблюдение: `target/np-task2/e2e-1.log` (143 строки `line 337`) и журнал `target/e2e/single-instance/20261130-014818-20814/log:31` (01:48:27 → 01:48:47); то же в отдельном прогоне `target/np-task2/si-appkit-alone-1.log` (142 строки). Пункт при этом `pass`, код сценария 0.

Нужно создавать `$run/cleanup` до первого вызова `stop_profile` (в `prepare` или в самой `stop_profile`) и проверить, что владелец `start-folder` выходит в конце пункта.
