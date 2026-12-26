# Пример с открытым кодом

Для просмотра нажмите «Пример Prometheus» в стартовом окне или запустите MCP с аргументом `--pilot`. Для редактирования поместите `catalog.yaml` и папку `decisions` в корень отдельного Git-репозитория каталога. После попадания этих файлов в основную ветку выберите корень репозитория и имя ветки в Synapse.

Найдите `/api/v1/query` и откройте «Влияние». Оба клиента отправляют запросы в Prometheus. Поэтому стрелки идут к Prometheus, а в список прямых потребителей попадают KEDA и Prometheus Adapter.

## Что подтверждено

В [задаче Prometheus #15443](https://github.com/prometheus/prometheus/issues/15443) описаны причины ограничения выдачи. Автор и дата в карточке решения соответствуют автору и дате слияния [PR #15552](https://github.com/prometheus/prometheus/pull/15552) в основную ветку Prometheus. Изменение вошло в [релиз 3.2.0](https://github.com/prometheus/prometheus/releases/tag/v3.2.0). [Контракт](https://github.com/prometheus/prometheus/blob/v3.2.0/docs/querying/api.md#instant-queries) допускает GET и POST. Версия схемы ответа отдельно не указана.

- [KEDA 2.17.2](https://github.com/kedacore/keda/blob/v2.17.2/pkg/scalers/prometheus_scaler.go#L197-L213) передаёт дополнительные параметры запроса. При нескольких результатах [проверка в KEDA](https://github.com/kedacore/keda/blob/v2.17.2/pkg/scalers/prometheus_scaler.go#L258-L266) возвращает ошибку.
- В Prometheus Adapter 0.12.0 [путь запроса](https://github.com/kubernetes-sigs/prometheus-adapter/blob/v0.12.0/pkg/client/api.go#L138-L142) используется в [методе Query](https://github.com/kubernetes-sigs/prometheus-adapter/blob/v0.12.0/pkg/client/api.go#L187-L204). Метод не устанавливает `limit`.

## Что предстоит проверить

Гипотеза для QA — при `limit=1` KEDA может принять один из нескольких рядов за единственный результат. Проверяйте это только в тестовой среде. Оба сценария в каталоге предложены для пилота, на работающем кластере их пока не выполняли.

Владельцами указаны публичные проекты и организация GitHub. Дата проверки отражает чтение кода по указанным тегам. В примере нет сведений о конкретном развёртывании, составе внутренней команды или других клиентах Prometheus.
