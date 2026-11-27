What: a system that finds suspicious vessels along Romania's Black Sea coast and the Danube mouth, and explains why each one is suspicious. It matches Sentinel-1 radar detections against AIS to find two kinds of problems:

Dark vessels: seen by radar but not broadcasting AIS.
Position mismatches: AIS says the ship is somewhere other than where radar sees it.

For each mismatch, it checks whether the anomaly looks like jamming or deliberate spoofing. Jamming hits every ship in an area at once, so many positions jump or freeze together. Spoofing to hide hits one ship, whose position drifts while its neighbours stay normal. GPSJam interference maps serve as backup evidence. Between radar passes, Kinéis satellite IoT tripwires on remote riverbanks listen for engine noise at night and send an alert within minutes, even where there's no mobile coverage. When a tripwire alert and a radar detection of a dark vessel happen close together in time and place, the system links them into one case and raises its risk level. Every vessel also keeps a history: how many times it was dark, jammed or suspicious, and where. Operators get a map, a risk level, a verdict per vessel (normal / jammed / suspicious / dark) and a plain-language explanation. After each inspection, the duty officer marks the result ("clear" or "violation"), and this feedback is used to tune the rules so the verdicts get more accurate over time.

For whom: the duty officer at the Romanian Border Police (including the Coast Guard) on the Black Sea and Danube border, who decides where to send patrols and which vessels to inspect.

Who: our 7-person CASSINI Hackathon team, combining Copernicus radar data, AIS analysis, Kinéis satellite IoT and web development.

Why: smugglers and sanctions-evaders switch off AIS or fake their position to stay invisible, and patrolling everywhere is impossible. At the same time, Romania's Chief of Defense has confirmed that GNSS jamming and spoofing happen weekly along the coast, so many innocent ships also show erratic positions. Operators drown in alarms and can't tell who is a threat. We show where dark vessels keep appearing and which anomalies are deliberate, so patrols and inspections go to the vessels that are actually suspicious. Repeat offenders stand out through their history, and the system learns from every inspection.

Who buys: first the Romanian Border Police, through a pilot funded by EU grants. Then customs, ports such as Constanța, and other Black Sea and Baltic coastal authorities facing the same jamming. Business model: platform subscription per monitored area, plus a fee per Kinéis ground unit.

Key facts for Q&A
Sentinel-1: Sentinel-1C and 1D have been back on a 6-day repeat cycle since 24 June 2026, with more frequent passes at Romania's latitude (ascending + descending). Radar gives snapshots every few days, not continuous coverage.
Jamming: Romania's Chief of Defense said in May 2025 that GNSS spoofing and jamming "occur weekly" along the coast (Constanța, Danube Delta, Snake Island corridor).
Kinéis: 25-satellite LEO constellation that aims to bring revisit down to about 15 minutes. The satellites also carry AIS receivers, so Kinéis could become a future AIS source.
Kit: KIM1 + Grove Beginner Kit (sound, light, accelerometer, temperature/humidity, pressure, button). 23-byte (184-bit) payload, delivered over MQTT via AllThingsTalk / Verhaert Connect. Must be outdoors, sends only during satellite passes. Has no GNSS receiver and no RF sensing.
Dark ≠ guilty: many dark vessels are legal. That's why we give verdicts with explanations instead of raw alarms.
Data sources
Source	Use	Limits
Global Fishing Watch API (public-global-sar-presence)	Sentinel-1 detections already matched or unmatched with AIS, for history and heatmaps	~5-day lag; non-commercial use only
aisstream.io	Live AIS over websocket, consumed on our Bun/Hono backend	Live only, no history; beta; Romanian coast coverage unverified
Copernicus Data Space (Sentinel Hub)	Sentinel-1 GRD scenes for our own detections	Need our own ship detector
GPSJam.org	Backup interference evidence	Daily aggregates from aircraft ADS-B, not exact times
Kinéis kit	Riverbank tripwire alerts, linked with radar detections into single cases	Delivery depends on satellite passes
Kinéis message layout (23 bytes)
Bytes	Field
1	event type (engine / manual report / tamper / heartbeat)
4	timestamp
2	peak sound level
2	how long the sound lasted (s)
2	light level
1	tamper flag
2	temperature
9	free (battery, sequence number, spare)
