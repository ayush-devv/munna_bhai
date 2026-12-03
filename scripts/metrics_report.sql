-- p50 / p95 latency per stage per capture_target over the last 7 days.
-- Nearest-rank percentiles (SQLite has no percentile function): the p-th
-- percentile is the smallest ms whose rank r satisfies r * 100 >= n * p.
--
-- Usage (macOS):
--   sqlite3 -header -column \
--     "$HOME/Library/Application Support/com.screenassistant.app/screen-assistant.sqlite" \
--     < scripts/metrics_report.sql
WITH recent AS (
  SELECT stage, COALESCE(capture_target, '-') AS capture_target, ms
  FROM metrics
  WHERE ts >= CAST(strftime('%s', 'now') AS INTEGER) - 7 * 86400
    AND ms IS NOT NULL
),
ranked AS (
  SELECT
    stage,
    capture_target,
    ms,
    ROW_NUMBER() OVER (PARTITION BY stage, capture_target ORDER BY ms) AS rn,
    COUNT(*)     OVER (PARTITION BY stage, capture_target)             AS n
  FROM recent
)
SELECT
  stage,
  capture_target,
  MAX(n)                                AS samples,
  MIN(CASE WHEN rn * 100 >= n * 50 THEN ms END) AS p50_ms,
  MIN(CASE WHEN rn * 100 >= n * 95 THEN ms END) AS p95_ms,
  MAX(ms)                               AS max_ms
FROM ranked
GROUP BY stage, capture_target
ORDER BY stage, capture_target;
