# Carpathum Grid

**Telling GPS-jamming victims from sanctions evaders in the Black Sea, with proof from Copernicus radar.**

12th CASSINI Hackathon, Bucharest, 27–29 November 2026. Challenge #3: Countering transnational crime and terrorism with space data.

---

## Problem

GPS jamming is constant in the Black Sea. Windward counted 471 ships hit by jamming in a single month. Because of it, innocent ships look "dark" or suspicious, while real sanctions evaders fake their positions on purpose. Today, compliance teams can't tell the two apart.

## What it does

Carpathum Grid checks a voyage and tells a **victim** from a **liar**:

- **Victim:** every ship around it was jammed at the same time. Positions jump or freeze together across the area.
- **Liar:** its neighbours look normal, and only this ship jumped. Its position drifts on its own.

The proof comes from open **Copernicus Sentinel-1** radar. We match radar detections against AIS to find two kinds of problems:

- **Dark vessels:** seen by radar but not broadcasting AIS.
- **Position mismatches:** AIS says the ship is somewhere other than where radar sees it.

GPSJam interference maps serve as backup evidence. On the Danube, **Kinéis** satellite IoT tripwires on remote riverbanks detect engine noise at night and send an alert within minutes, even where there's no mobile coverage. When a tripwire alert and a radar detection happen close together in time and place, they are linked into one case.

Every vessel keeps a history: how many times it was dark, jammed or suspicious, and where. Each voyage gets a verdict (**normal / jammed / suspicious / dark**), a risk level and a plain-language explanation. After a decision, the customer marks the outcome, and this feedback is used to tune the rules so the verdicts get more accurate over time.

## Who pays

**Insurers and P&I clubs.** Under the EU's 19th sanctions package they can't insure listed vessels, so they have to screen every voyage. A mistake is costly either way:

- Insure an evader, and you face fines and reputational damage.
- Refuse an innocent ship, and you lose a client.

**For whom:** the compliance and underwriting teams at insurers, P&I clubs and marine brokers who have to decide whether a voyage can be covered.

## What exists

Windward, Kpler and Pole Star already track dark vessels, which shows the market is real. But they're expensive and built for global coverage.

## Our edge

- **Victim vs liar, not just "dark".** We compare each ship with its neighbours, the method recommended by marine insurance lawyers (Kennedys).
- **Open, checkable proof.** Evidence comes from open Copernicus Sentinel-1 radar, so a verdict can be shown and defended.
- **Regional focus.** We cover the Black Sea, with Kinéis covering the Danube.
- **Affordable.** We sell a per-voyage report to regional brokers and insurers instead of a global subscription.

## Business model

A per-voyage screening report for regional brokers, insurers and P&I clubs, with an optional subscription for teams that screen many voyages.

## Who we are

Our 7-person CASSINI Hackathon team, combining Copernicus radar data, AIS analysis, Kinéis satellite IoT and web development.

---

## Key facts for Q&A

- **Sentinel-1:** Sentinel-1C and 1D have been back on a 6-day repeat cycle since 24 June 2026, with more frequent passes at Romania's latitude (ascending + descending). Radar gives snapshots every few days, not continuous coverage.
- **Jamming:** Romania's Chief of Defense said in May 2025 that GNSS spoofing and jamming "occur weekly" along the coast (Constanța, Danube Delta, Snake Island corridor). Lloyd's List reports an average of 164 ships a day with disrupted AIS.
- **Spoofing and sanctions:** Kpler reports that 80% of spoofing vessels are sanctioned within a year.
- **EU 19th sanctions package:** 557 vessels listed, and insurance for them is banned.
- **Kinéis:** a 25-satellite LEO constellation that aims to bring revisit down to about 15 minutes. The satellites also carry AIS receivers, so Kinéis could become a future AIS source.
- **Dark ≠ guilty:** many dark vessels are legal, and losing AIS to jamming looks exactly like switching it off on purpose. That's why we give verdicts with explanations instead of raw alarms.

## Technologies

| Technology | Use | Limits |
|---|---|---|
| Copernicus Sentinel-1 | Radar detections of vessels, compared against AIS positions; the proof behind each verdict | Snapshots every few days |
| Live AIS feed | Ship positions to compare against radar and neighbours | Coverage of the Romanian coast unverified |
| GPSJam.org | Backup interference evidence | Daily aggregates from aircraft, not exact times |
| Kinéis KIM1 kit + SeeedStudio Grove Beginner Kit | Riverbank tripwires on the Danube that detect engine noise at night, linked with radar detections into single cases | Must be outdoors; sends only during satellite passes |
| All Things Talk / Verhaert Connect platform | Receives the Kinéis messages (MQTT, 184-bit payload) | Delivery depends on satellite passes |

---

## Sources

The most useful ones for the pitch come first in each group. Lloyd's List and Bloomberg may be paywalled.

### GPS jamming in the Black Sea

- [Lloyd's List: Critical compliance tool compromised by GPS jamming](https://www.lloydslist.com/LL1150678/Critical-compliance-tool-compromised-by-GPS-jamming). Our key source: on average 164 ships a day have disrupted AIS, and compliance teams can't tell victims from evaders.
- [Lloyd's List: Black Sea shipping hit by rising Russian GPS jamming](https://www.lloydslist.com/LL1148493/Black-Sea-shipping-hit-by-rising-Russian-GPS-jamming). Hundreds of ships "appear" at a Moscow airport.
- [Windward: New GPS jamming hotspot at Russian oil port](https://windward.ai/blog/new-gps-jamming-hotspot-seen-at-third-russian-oil-export-port/). 471 ships hit in 30 days.
- [GPS Jamming in the Black Sea Today](https://gpsinterference.com/region/black-sea). Live stats: interference in about 51% of areas.
- [RFE/RL: Suspected Russian GPS jamming in Black Sea region](https://www.rferl.org/a/russia-gps-jamming-black-sea-romania-bulgaria-ukraine/32655397.html). Covers Romania and Bulgaria.
- [Bloomberg: Ukraine warns ships of scrambled GPS in Black Sea](https://www.bloomberg.com/news/articles/2024-07-19/ukraine-warns-ships-that-satnav-is-being-scrambled-in-black-sea)
- [WIRED: When a tanker vanishes](https://www.wired.com/story/black-sea-ship-hacking-russia/). A captain describes 20+ ships "landing" at Gelendzhik airport.
- [arXiv: Measuring large-scale GPS spoofing in maritime traffic](https://arxiv.org/html/2609.37676). Research study: 902 to 2,297 ships affected in the Black Sea.

### Shadow fleet position spoofing

- [Windward: Seven shadow fleet tankers fake AIS near the Bosphorus](https://windward.ai/blog/seven-shadow-fleet-tankers-spoof-ais-to-hide-novorossiysk-voyages/). A real example of the "liars".
- [Splash247: AIS spoofing sends Black Sea tankers to Peru](https://splash247.com/ais-spoofing-sends-black-sea-tankers-to-peru/)
- [Windward: How the shadow fleet exploits AIS](https://windward.ai/blog/how-the-shadow-fleet-exploits-ais/). Shows that losing AIS to jamming looks exactly like switching it off on purpose.
- [NYT: Fake signals and American insurance](https://www.nytimes.com/interactive/2023/05/30/world/asia/russia-oil-ships-sanctions.html). How spoofing puts insurers at risk.

### Insurers and sanctions

- [Kpler: AIS spoofing vs GNSS interference, why the distinction decides the claim](https://www.kpler.com/blog/ais-spoofing-vs-gnss-interference-why-the-distinction-decides-the-claim). Key for our edge: 80% of spoofing vessels are sanctioned within a year.
- [Kpler: How maritime intelligence is transforming underwriting](https://www.kpler.com/blog/from-snapshot-to-signal-how-maritime-intelligence-is-transforming-underwriting-risk-models)
- [Kennedys: Spoofing and jamming, risks for marine insurers](https://www.kennedyslaw.com/en/thought-leadership/article/2025/spoofing-and-jamming-evolving-geopolitical-risks-for-marine-insurers/). Recommends comparing a ship with its neighbours, which is exactly our method.
- [UK P&I Club circular: innocent vessels accused of sanctions evasion](https://www.ukpandi.com/fileadmin/uploads/ukpandi/Documents/uk-p-i-club/news-and-resources/circulars/2020/uk_circular_7-20.pdf)
- [IG P&I: Importance of ships complying with AIS rules](https://www.igpandi.org/article/the-international-group-clubs-discuss-the-importance-of-ships-complying-with-the-requirement-to-use-a-ships-automated-information-system-ais/)
- [The Swedish Club: Sanctions and due diligence guidance](https://www.swedishclub.com/uploads/2026/02/Sanctions-and-Due-Diligence-Guidance-for-Members.pdf). The club screens every voyage.
- [Gard: GPS interference in conflict zones](https://gard.no/en/insights/gps-interference-in-geopolitical-conflict-zones/)
- [EU 19th sanctions package](https://finance.ec.europa.eu/news/eu-adopts-19th-package-sanctions-against-russia-2025-10-23_en). 557 vessels listed, and insurance for them is banned.
