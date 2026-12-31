WITH counts AS (
    SELECT work,
        sum(kind='repair') repairs, sum(kind='resumed') resumes, sum(kind='retried') retries,
        sum(kind='cli_timeout') timeouts, sum(kind='cli_idle') idle,
        sum(kind='cli_exit') exits, sum(kind='invalid_output') invalid,
        sum(kind='review_error') reviews
    FROM events GROUP BY work
), durations AS (
    SELECT work,sum(elapsed_ms) elapsed FROM mission_calls GROUP BY work
)
SELECT role, json_extract(profile,'$.provider') provider, json_extract(profile,'$.model') model,
    count(*) total, sum(state='completed') completed, sum(state='blocked') blocked,
    sum(state IN ('failed','review_failed')) failed,sum(state='interrupted') interrupted,
    CAST(avg(elapsed) AS INTEGER) avg_ms,
    sum(repairs) repairs,sum(resumes) resumes,sum(retries) retries,sum(timeouts) timeouts,
    sum(idle) idle,sum(exits) exits,sum(invalid) invalid,sum(reviews) reviews
FROM work LEFT JOIN counts ON counts.work=work.id LEFT JOIN durations ON durations.work=work.id
WHERE role<>'decision' AND state IN ('completed','blocked','failed','review_failed','interrupted')
GROUP BY role,provider,model ORDER BY total DESC,role,provider,model
