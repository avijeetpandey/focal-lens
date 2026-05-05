-- focal-lens seed data
-- Covers: batches, log/network/interaction/lifecycle events, workflow bundle

-- ── Batches ─────────────────────────────────────────────────────────────────

INSERT INTO batches (batch_id, received_at, device_id, app_version, os_name,
                     event_count, flush_reason, flush_trigger_workflow_id,
                     sdk_version, compressed_bytes)
VALUES
  ('batch-001', NOW() - INTERVAL '2 minutes',  'dev-a1b2c3d4', '2.1.0', 'iOS 17.4',     18, 'threshold', 'wf-monitor-errors', '0.3.1', 14820),
  ('batch-002', NOW() - INTERVAL '8 minutes',  'dev-e5f6a7b8', '2.0.5', 'Android 14',    12, 'manual',    '',                  '0.3.1', 9640),
  ('batch-003', NOW() - INTERVAL '15 minutes', 'dev-c9d0e1f2', '2.1.0', 'Android 14',    25, 'threshold', 'wf-monitor-errors', '0.3.1', 21000),
  ('batch-004', NOW() - INTERVAL '32 minutes', 'dev-g3h4i5j6', '1.9.8', 'iOS 17.2',      8,  'periodic',  '',                  '0.3.1', 6400),
  ('batch-005', NOW() - INTERVAL '1 hour',     'dev-k7l8m9n0', '2.1.0', 'Android 14',    30, 'crash',     '',                  '0.3.1', 26000),
  ('batch-006', NOW() - INTERVAL '2 hours',    'dev-a1b2c3d4', '2.1.0', 'iOS 17.4',      14, 'manual',    '',                  '0.3.1', 11200),
  ('batch-007', NOW() - INTERVAL '3 hours',    'dev-e5f6a7b8', '2.0.5', 'Android 14',    20, 'threshold', 'wf-high-latency',   '0.3.1', 17600),
  ('batch-008', NOW() - INTERVAL '5 hours',    'dev-c9d0e1f2', '2.1.0', 'Android 14',    16, 'sdk_stop',  '',                  '0.3.1', 12800),
  ('batch-009', NOW() - INTERVAL '8 hours',    'dev-g3h4i5j6', '1.9.8', 'iOS 17.2',      22, 'periodic',  '',                  '0.3.1', 18480),
  ('batch-010', NOW() - INTERVAL '12 hours',   'dev-k7l8m9n0', '2.1.0', 'Android 14',    35, 'threshold', 'wf-monitor-errors', '0.3.1', 30800),
  ('batch-011', NOW() - INTERVAL '18 hours',   'dev-a1b2c3d4', '2.1.0', 'iOS 17.4',      10, 'manual',    '',                  '0.3.1', 8200),
  ('batch-012', NOW() - INTERVAL '24 hours',   'dev-e5f6a7b8', '2.0.5', 'Android 14',    28, 'crash',     '',                  '0.3.1', 24000),
  ('batch-013', NOW() - INTERVAL '30 hours',   'dev-c9d0e1f2', '2.1.0', 'Android 14',    19, 'periodic',  '',                  '0.3.1', 15960),
  ('batch-014', NOW() - INTERVAL '36 hours',   'dev-g3h4i5j6', '1.9.8', 'iOS 17.2',      11, 'sdk_stop',  '',                  '0.3.1', 9020),
  ('batch-015', NOW() - INTERVAL '42 hours',   'dev-k7l8m9n0', '2.1.0', 'Android 14',    42, 'threshold', 'wf-high-latency',   '0.3.1', 36400)
ON CONFLICT (batch_id) DO NOTHING;


-- ── Events: batch-001 (mixed log + network + interaction + lifecycle) ─────────

INSERT INTO events (batch_id, event_id, sequence_number, monotonic_ns, kind, severity, message, extra)
VALUES
  -- Lifecycle
  ('batch-001', 'evt-001-01', 1,  100000000,  'lifecycle',    'info',  'app_foreground',
    '{"event_type":"app_foreground","previous_state":"background"}'),
  -- Log events
  ('batch-001', 'evt-001-02', 2,  200000000,  'log',          'debug', 'User session initialized',
    '{"user_id":"usr-88f2","session_id":"sess-abc123"}'),
  ('batch-001', 'evt-001-03', 3,  350000000,  'log',          'info',  'Loading dashboard',
    '{"screen":"HomeScreen","route":"/home"}'),
  -- Network
  ('batch-001', 'evt-001-04', 4,  500000000,  'network',      'info',  'GET /api/v2/feed → 200',
    '{"method":"GET","url":"https://api.example.com/api/v2/feed","status_code":200,"duration_ms":143,"request_bytes":0,"response_bytes":8240}'),
  ('batch-001', 'evt-001-05', 5,  650000000,  'network',      'info',  'GET /api/v2/user/profile → 200',
    '{"method":"GET","url":"https://api.example.com/api/v2/user/profile","status_code":200,"duration_ms":87,"request_bytes":0,"response_bytes":1320}'),
  -- Interaction
  ('batch-001', 'evt-001-06', 6,  800000000,  'interaction',  'info',  'interaction on btn-refresh',
    '{"element_id":"btn-refresh","screen":"HomeScreen","action":"tap"}'),
  -- Network with error
  ('batch-001', 'evt-001-07', 7,  950000000,  'network',      'warn',  'POST /api/v2/analytics → 429',
    '{"method":"POST","url":"https://api.example.com/api/v2/analytics","status_code":429,"duration_ms":312,"request_bytes":2048,"response_bytes":128,"error_message":"Rate limit exceeded"}'),
  -- More logs
  ('batch-001', 'evt-001-08', 8,  1100000000, 'log',          'warn',  'API rate limit hit; backing off 5s',
    '{"endpoint":"/api/v2/analytics","retry_after_ms":5000}'),
  ('batch-001', 'evt-001-09', 9,  1250000000, 'log',          'info',  'Retry succeeded',
    '{"endpoint":"/api/v2/analytics","attempt":2}'),
  ('batch-001', 'evt-001-10', 10, 1400000000, 'network',      'info',  'POST /api/v2/analytics → 200',
    '{"method":"POST","url":"https://api.example.com/api/v2/analytics","status_code":200,"duration_ms":198,"request_bytes":2048,"response_bytes":64}'),
  ('batch-001', 'evt-001-11', 11, 1550000000, 'interaction',  'info',  'interaction on card-item-42',
    '{"element_id":"card-item-42","screen":"HomeScreen","action":"tap"}'),
  ('batch-001', 'evt-001-12', 12, 1700000000, 'log',          'info',  'Navigation: HomeScreen → DetailScreen',
    '{"from":"HomeScreen","to":"DetailScreen","item_id":"item-42"}'),
  ('batch-001', 'evt-001-13', 13, 1850000000, 'network',      'info',  'GET /api/v2/items/42 → 200',
    '{"method":"GET","url":"https://api.example.com/api/v2/items/42","status_code":200,"duration_ms":112,"request_bytes":0,"response_bytes":4096}'),
  ('batch-001', 'evt-001-14', 14, 2000000000, 'interaction',  'info',  'interaction on btn-share',
    '{"element_id":"btn-share","screen":"DetailScreen","action":"tap"}'),
  ('batch-001', 'evt-001-15', 15, 2150000000, 'log',          'debug', 'Share sheet displayed',
    '{"share_target":"system","item_id":"item-42"}'),
  ('batch-001', 'evt-001-16', 16, 2300000000, 'network',      'info',  'POST /api/v2/share → 201',
    '{"method":"POST","url":"https://api.example.com/api/v2/share","status_code":201,"duration_ms":224,"request_bytes":512,"response_bytes":256}'),
  ('batch-001', 'evt-001-17', 17, 2450000000, 'log',          'info',  'Share completed',
    '{"platform":"twitter","item_id":"item-42"}'),
  ('batch-001', 'evt-001-18', 18, 2600000000, 'lifecycle',    'info',  'app_background',
    '{"event_type":"app_background","reason":"user_action"}')
ON CONFLICT DO NOTHING;


-- ── Events: batch-002 (mostly log + some network) ───────────────────────────

INSERT INTO events (batch_id, event_id, sequence_number, monotonic_ns, kind, severity, message, extra)
VALUES
  ('batch-002', 'evt-002-01', 1,  100000000,  'lifecycle',    'info',  'app_start',
    '{"event_type":"app_start","cold_start":true}'),
  ('batch-002', 'evt-002-02', 2,  300000000,  'log',          'info',  'App launched in 1.4s',
    '{"launch_time_ms":1432,"cold_start":true}'),
  ('batch-002', 'evt-002-03', 3,  500000000,  'network',      'info',  'GET /api/v1/config → 200',
    '{"method":"GET","url":"https://api.example.com/api/v1/config","status_code":200,"duration_ms":67,"request_bytes":0,"response_bytes":2048}'),
  ('batch-002', 'evt-002-04', 4,  700000000,  'log',          'debug', 'Remote config applied',
    '{"flags":{"dark_mode":true,"feature_x":false},"version":"v42"}'),
  ('batch-002', 'evt-002-05', 5,  900000000,  'network',      'error', 'GET /api/v1/notifications → 503',
    '{"method":"GET","url":"https://api.example.com/api/v1/notifications","status_code":503,"duration_ms":5001,"request_bytes":0,"response_bytes":0,"error_message":"Service unavailable"}'),
  ('batch-002', 'evt-002-06', 6,  1100000000, 'log',          'error', 'Notification fetch failed after 3 retries',
    '{"attempts":3,"last_error":"503 Service unavailable"}'),
  ('batch-002', 'evt-002-07', 7,  1300000000, 'log',          'warn',  'Showing cached notifications (stale by 4m)',
    '{"cached_count":12,"stale_ms":240000}'),
  ('batch-002', 'evt-002-08', 8,  1500000000, 'interaction',  'info',  'interaction on tab-notifications',
    '{"element_id":"tab-notifications","screen":"TabBar","action":"tap"}'),
  ('batch-002', 'evt-002-09', 9,  1700000000, 'log',          'trace', 'Rendered notification list (12 items)',
    '{"item_count":12,"render_ms":24}'),
  ('batch-002', 'evt-002-10', 10, 1900000000, 'network',      'info',  'PATCH /api/v1/notifications/read → 200',
    '{"method":"PATCH","url":"https://api.example.com/api/v1/notifications/read","status_code":200,"duration_ms":88,"request_bytes":64,"response_bytes":32}'),
  ('batch-002', 'evt-002-11', 11, 2100000000, 'log',          'info',  'Marked 3 notifications as read',
    '{"count":3}'),
  ('batch-002', 'evt-002-12', 12, 2300000000, 'lifecycle',    'info',  'app_background',
    '{"event_type":"app_background","reason":"home_button"}')
ON CONFLICT DO NOTHING;


-- ── Events: batch-005 (crash batch — error + fatal logs) ────────────────────

INSERT INTO events (batch_id, event_id, sequence_number, monotonic_ns, kind, severity, message, extra)
VALUES
  ('batch-005', 'evt-005-01', 1,  100000000,  'lifecycle',    'info',  'app_start',
    '{"event_type":"app_start","cold_start":false}'),
  ('batch-005', 'evt-005-02', 2,  250000000,  'log',          'info',  'Restoring session for user usr-7f3a',
    '{"user_id":"usr-7f3a","session_id":"sess-xyz789"}'),
  ('batch-005', 'evt-005-03', 3,  400000000,  'network',      'info',  'GET /api/v2/profile → 200',
    '{"method":"GET","url":"https://api.example.com/api/v2/profile","status_code":200,"duration_ms":98}'),
  ('batch-005', 'evt-005-04', 4,  600000000,  'log',          'debug', 'Starting background sync',
    '{"queue_depth":7}'),
  ('batch-005', 'evt-005-05', 5,  800000000,  'network',      'error', 'PUT /api/v2/sync → 500',
    '{"method":"PUT","url":"https://api.example.com/api/v2/sync","status_code":500,"duration_ms":3200,"error_message":"Internal server error"}'),
  ('batch-005', 'evt-005-06', 6,  1000000000, 'log',          'error', 'Sync failed: server returned 500',
    '{"attempt":1,"will_retry":true}'),
  ('batch-005', 'evt-005-07', 7,  1200000000, 'network',      'error', 'PUT /api/v2/sync → 500',
    '{"method":"PUT","url":"https://api.example.com/api/v2/sync","status_code":500,"duration_ms":3450,"error_message":"Internal server error"}'),
  ('batch-005', 'evt-005-08', 8,  1400000000, 'log',          'error', 'Sync failed: server returned 500',
    '{"attempt":2,"will_retry":true}'),
  ('batch-005', 'evt-005-09', 9,  1600000000, 'log',          'warn',  'Memory pressure warning received',
    '{"available_mb":48,"threshold_mb":64}'),
  ('batch-005', 'evt-005-10', 10, 1800000000, 'log',          'error', 'Out of memory: failed to allocate image cache',
    '{"requested_bytes":16777216,"available_bytes":2048000}'),
  ('batch-005', 'evt-005-11', 11, 1850000000, 'log',          'fatal', 'SIGSEGV in ImageDecoder::decode()',
    '{"signal":"SIGSEGV","thread":"io-worker-3","backtrace":["ImageDecoder::decode()","BitmapCache::load()","UIImageView::setImage()"]}'),
  ('batch-005', 'evt-005-12', 12, 1851000000, 'lifecycle',    'fatal', 'app_crash',
    '{"event_type":"app_crash","signal":"SIGSEGV","build":"2.1.0+build.1042"}')
ON CONFLICT DO NOTHING;


-- ── Events: batch-007 (high-latency threshold batch) ────────────────────────

INSERT INTO events (batch_id, event_id, sequence_number, monotonic_ns, kind, severity, message, extra)
VALUES
  ('batch-007', 'evt-007-01', 1,  100000000,  'log',          'info',  'Checkout flow started',
    '{"cart_items":3,"cart_total_usd":124.99}'),
  ('batch-007', 'evt-007-02', 2,  300000000,  'network',      'info',  'GET /api/v2/cart/validate → 200',
    '{"method":"GET","url":"https://api.example.com/api/v2/cart/validate","status_code":200,"duration_ms":234}'),
  ('batch-007', 'evt-007-03', 3,  600000000,  'interaction',  'info',  'interaction on btn-checkout',
    '{"element_id":"btn-checkout","screen":"CartScreen","action":"tap"}'),
  ('batch-007', 'evt-007-04', 4,  700000000,  'network',      'warn',  'POST /api/v2/payments/init → 200',
    '{"method":"POST","url":"https://api.example.com/api/v2/payments/init","status_code":200,"duration_ms":1840,"request_bytes":512,"response_bytes":1024}'),
  ('batch-007', 'evt-007-05', 5,  2600000000, 'log',          'warn',  'Payment init took 1840ms (threshold 1000ms)',
    '{"duration_ms":1840,"threshold_ms":1000,"triggered_workflow":"wf-high-latency"}'),
  ('batch-007', 'evt-007-06', 6,  2800000000, 'network',      'info',  'POST /api/v2/payments/confirm → 200',
    '{"method":"POST","url":"https://api.example.com/api/v2/payments/confirm","status_code":200,"duration_ms":654,"request_bytes":256,"response_bytes":512}'),
  ('batch-007', 'evt-007-07', 7,  3500000000, 'log',          'info',  'Payment confirmed',
    '{"transaction_id":"txn-884422","amount_usd":124.99}'),
  ('batch-007', 'evt-007-08', 8,  3700000000, 'network',      'info',  'POST /api/v2/orders → 201',
    '{"method":"POST","url":"https://api.example.com/api/v2/orders","status_code":201,"duration_ms":187}'),
  ('batch-007', 'evt-007-09', 9,  3900000000, 'interaction',  'info',  'interaction on btn-view-order',
    '{"element_id":"btn-view-order","screen":"ConfirmationScreen","action":"tap"}'),
  ('batch-007', 'evt-007-10', 10, 4100000000, 'log',          'info',  'Order created: ord-991122',
    '{"order_id":"ord-991122","items":3}'),
  ('batch-007', 'evt-007-11', 11, 4300000000, 'network',      'info',  'GET /api/v2/orders/ord-991122 → 200',
    '{"method":"GET","url":"https://api.example.com/api/v2/orders/ord-991122","status_code":200,"duration_ms":95}'),
  ('batch-007', 'evt-007-12', 12, 4500000000, 'log',          'info',  'Order detail loaded',
    '{"order_id":"ord-991122","status":"confirmed"}')
ON CONFLICT DO NOTHING;


-- ── Events: batch-010 (large batch, varied severities) ──────────────────────

INSERT INTO events (batch_id, event_id, sequence_number, monotonic_ns, kind, severity, message, extra)
VALUES
  ('batch-010', 'evt-010-01', 1,  100000000,  'lifecycle',    'info',  'app_start',
    '{"event_type":"app_start","cold_start":true,"launch_time_ms":1892}'),
  ('batch-010', 'evt-010-02', 2,  2000000000, 'log',          'trace', 'ViewTree layout pass 1 complete',
    '{"duration_ms":12,"nodes":84}'),
  ('batch-010', 'evt-010-03', 3,  2200000000, 'network',      'info',  'GET /api/v3/feed?page=1 → 200',
    '{"method":"GET","url":"https://api.example.com/api/v3/feed","status_code":200,"duration_ms":156,"response_bytes":16384}'),
  ('batch-010', 'evt-010-04', 4,  2400000000, 'log',          'debug', 'Feed items loaded: 20',
    '{"count":20,"page":1,"has_more":true}'),
  ('batch-010', 'evt-010-05', 5,  2600000000, 'interaction',  'info',  'interaction on feed-item-1',
    '{"element_id":"feed-item-1","screen":"FeedScreen","action":"swipe_right"}'),
  ('batch-010', 'evt-010-06', 6,  2800000000, 'network',      'info',  'POST /api/v3/reactions → 200',
    '{"method":"POST","url":"https://api.example.com/api/v3/reactions","status_code":200,"duration_ms":88}'),
  ('batch-010', 'evt-010-07', 7,  3000000000, 'interaction',  'info',  'interaction on feed-item-3',
    '{"element_id":"feed-item-3","screen":"FeedScreen","action":"swipe_left"}'),
  ('batch-010', 'evt-010-08', 8,  3200000000, 'log',          'debug', 'Prefetching next page',
    '{"page":2}'),
  ('batch-010', 'evt-010-09', 9,  3400000000, 'network',      'info',  'GET /api/v3/feed?page=2 → 200',
    '{"method":"GET","url":"https://api.example.com/api/v3/feed","status_code":200,"duration_ms":178,"response_bytes":14800}'),
  ('batch-010', 'evt-010-10', 10, 3600000000, 'log',          'info',  'Media prefetch complete: 8 items',
    '{"prefetched":8,"cache_hit_rate":0.62}'),
  ('batch-010', 'evt-010-11', 11, 3800000000, 'network',      'warn',  'GET /api/v3/ads?slot=banner → 408',
    '{"method":"GET","url":"https://api.example.com/api/v3/ads","status_code":408,"duration_ms":8000,"error_message":"Request timeout"}'),
  ('batch-010', 'evt-010-12', 12, 4000000000, 'log',          'warn',  'Ad slot banner timed out; showing fallback',
    '{"slot":"banner","timeout_ms":8000}'),
  ('batch-010', 'evt-010-13', 13, 4200000000, 'interaction',  'info',  'interaction on btn-search',
    '{"element_id":"btn-search","screen":"FeedScreen","action":"tap"}'),
  ('batch-010', 'evt-010-14', 14, 4400000000, 'network',      'info',  'GET /api/v3/search?q=kotlin → 200',
    '{"method":"GET","url":"https://api.example.com/api/v3/search","status_code":200,"duration_ms":203,"response_bytes":9600}'),
  ('batch-010', 'evt-010-15', 15, 4600000000, 'log',          'info',  'Search results rendered: 15 items',
    '{"query":"kotlin","result_count":15}'),
  ('batch-010', 'evt-010-16', 16, 4800000000, 'interaction',  'info',  'interaction on result-item-2',
    '{"element_id":"result-item-2","screen":"SearchScreen","action":"tap"}'),
  ('batch-010', 'evt-010-17', 17, 5000000000, 'network',      'info',  'GET /api/v3/content/result-item-2 → 200',
    '{"method":"GET","url":"https://api.example.com/api/v3/content/result-item-2","status_code":200,"duration_ms":134}'),
  ('batch-010', 'evt-010-18', 18, 5200000000, 'log',          'debug', 'Content view rendered in 38ms',
    '{"content_id":"result-item-2","render_ms":38}'),
  ('batch-010', 'evt-010-19', 19, 5400000000, 'interaction',  'info',  'interaction on btn-bookmark',
    '{"element_id":"btn-bookmark","screen":"ContentScreen","action":"tap"}'),
  ('batch-010', 'evt-010-20', 20, 5600000000, 'network',      'info',  'POST /api/v3/bookmarks → 201',
    '{"method":"POST","url":"https://api.example.com/api/v3/bookmarks","status_code":201,"duration_ms":76}'),
  ('batch-010', 'evt-010-21', 21, 5800000000, 'log',          'info',  'Item bookmarked',
    '{"content_id":"result-item-2","bookmark_id":"bm-33441"}'),
  ('batch-010', 'evt-010-22', 22, 6000000000, 'log',          'error', 'Image decode failed for thumbnail',
    '{"url":"https://cdn.example.com/img/t_3892.webp","error":"Invalid header"}'),
  ('batch-010', 'evt-010-23', 23, 6200000000, 'log',          'warn',  'Using placeholder image',
    '{"content_id":"result-item-2"}'),
  ('batch-010', 'evt-010-24', 24, 6400000000, 'lifecycle',    'info',  'app_background',
    '{"event_type":"app_background","reason":"home_button"}'),
  ('batch-010', 'evt-010-25', 25, 6600000000, 'log',          'debug', 'Background tasks scheduled: 3',
    '{"tasks":["sync_bookmarks","prefetch_feed","upload_analytics"]}')
ON CONFLICT DO NOTHING;


-- ── Workflow bundle ──────────────────────────────────────────────────────────
-- The bundle_pb column stores the proto-encoded WorkflowBundle bytes.
-- We insert a placeholder (empty bytes) since generating real proto
-- binary from SQL is impractical; the dashboard JSON editor can replace it.
-- The real bundle JSON is stored in the extra column for dashboard display.

-- For the dashboard workflows page to show data, we insert a human-readable
-- JSON representation directly into the workflow_bundles table.
-- The proxy PUT /v1/workflows endpoint can overwrite this with a real proto bundle.
INSERT INTO workflow_bundles (app_id, bundle_pb, etag, updated_at)
VALUES (
  'default',
  -- Minimal valid proto bytes for an empty WorkflowBundle (field 1: bundle_id string)
  -- This is a placeholder; use PUT /v1/workflows to push a real bundle.
  decode('0a00', 'hex'),
  'seed-placeholder-etag',
  NOW()
)
ON CONFLICT (app_id) DO NOTHING;
