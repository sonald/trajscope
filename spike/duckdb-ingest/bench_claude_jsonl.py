import duckdb, time, os, sys
src = os.path.expanduser('~/.claude/projects/**/*.jsonl')
out = sys.argv[1]
con = duckdb.connect()
con.execute("SET threads TO 8")
def t(label, sql, fetch=True):
    t0=time.time(); r=con.execute(sql); rows=r.fetchall() if fetch else None
    print(f"{label:46s} {time.time()-t0:6.2f}s", rows[:3] if rows else '')
t("1 raw scan count(*)", f"SELECT count(*) FROM read_ndjson_objects('{src}', maximum_object_size=67108864, ignore_errors=true)")
t("2 extract skeleton -> parquet", f"""
COPY (
 SELECT filename AS file,
   json->>'$.type' AS type, json->>'$.uuid' AS uuid, json->>'$.parentUuid' AS parent,
   json->>'$.sessionId' AS session, (json->>'$.isSidechain')::BOOLEAN AS sidechain,
   (json->>'$.timestamp')::TIMESTAMP AS ts, json->>'$.message.model' AS model,
   (json->>'$.message.usage.output_tokens')::BIGINT AS out_tok,
   (json->>'$.message.usage.cache_read_input_tokens')::BIGINT AS cache_read,
   json_extract_string(json, '$.message.content[*].type') AS block_types,
   json_extract_string(json, '$.message.content[*].name') AS tool_names,
   left(json_extract_string(json, '$.message.content[0].text'), 200) AS preview,
   strlen(json::VARCHAR) AS raw_bytes
 FROM read_ndjson_objects('{src}', maximum_object_size=67108864, ignore_errors=true, filename=true)
) TO '{out}' (FORMAT parquet, COMPRESSION zstd)""", fetch=False)
print("parquet MB", round(os.path.getsize(out)/1e6,2))
t("3 query: tokens by model", f"SELECT model, count(*), sum(out_tok) FROM '{out}' WHERE type='assistant' GROUP BY 1 ORDER BY 3 DESC")
t("4 query: top tools", f"SELECT tool, count(*) n FROM (SELECT unnest(tool_names) tool FROM '{out}' WHERE type='assistant') WHERE tool IS NOT NULL GROUP BY 1 ORDER BY 2 DESC LIMIT 5")
t("5 query: per-session stats", f"SELECT session, count(*), min(ts), max(ts), sum(raw_bytes) FROM '{out}' GROUP BY 1 ORDER BY 5 DESC LIMIT 3")
t("6 query: ILIKE over previews", f"SELECT count(*) FROM '{out}' WHERE preview ILIKE '%error%'")
