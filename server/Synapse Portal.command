#!/bin/sh
set -eu
umask 077
cd "$(dirname "$0")"
dir="${HOME:?}/Library/Application Support/dev.synapse.catalog/portal"
if [ ! -e "$dir" ]; then
    printf '%s\n' 'Synapse · первый запуск' '1  Пустой каталог команды' '2  Пример «Бронирования»' 'Введите 1 или 2 и нажмите Enter.'
    read -r choice
    case "$choice" in
        1) set -- --new team 'Моя команда' ;;
        2) set -- --demo ;;
        *) echo 'Запуск отменён.' >&2; exit 1 ;;
    esac
    mkdir -p "$(dirname "$dir")"
    echo 'Личный токен admin появится один раз. Сохраните его в менеджере паролей.'
    ./synapse-server init "$dir" "$@"
fi
echo 'Откройте в браузере адрес, который напечатает сервер. Для остановки нажмите Ctrl+C.'
exec ./synapse-server serve "$dir"
