# Carpathum Grid: Business Model

**A per-voyage screening report that tells insurers whether a ship in the Black Sea was a GPS-jamming victim or a sanctions evader.**

12th CASSINI Hackathon, Bucharest, 27–29 November 2026.

---

## 1. Team

| Role | Responsibility | Name |
|---|---|---|
| CEO | Leadership, business development, pitch | [name] |
| CTO | Copernicus / AIS data pipeline, verdict engine | [name] |
| CMO | Market research, sales approach | [name] |
| CDO | UI/UX: verdict screens, vessel risk report | [name] |
| CBO | Business model, value engineering | [name] |
| Engineers | Backend, frontend, Kinéis IoT | [names] |

**Team goal:** become the reference tool for Black Sea vessel screening, starting with one pilot customer.

---

## 2. Customer

### Persona

| | |
|---|---|
| **Role** | Sanctions compliance analyst or underwriter at a regional marine insurer, P&I club or marine broker |
| **Goal** | Decide quickly and defensibly whether a vessel or voyage can be covered |
| **Needs** | A clear verdict per voyage, evidence they can show to a regulator or a client, few false alarms |
| **Frustrations** | In the Black Sea, GPS jamming makes innocent ships look suspicious, and AIS gaps alone can't tell victims from liars |
| **Key influencers** | Head of compliance, underwriting manager, EU sanctions rules, the International Group of P&I Clubs |
| **Tools today** | AIS tracking platforms, sanctions lists, commercial screening databases, manual analysis |
| **Feature requests** | Per-voyage report, plain-language explanation, PDF for the file, watchlist alerts |

### Target segment selection

Team scores from 1 (low) to 5 (high).

| Criterion | Regional insurers & P&I clubs | Marine brokers & charterers | Port of Constanța & agents | Border Police & Customs |
|---|---|---|---|---|
| Market value (size, growth, margin) | 5 | 4 | 3 | 3 |
| Market access (competition, channels, regulation) | 3 | 4 | 4 | 2 |
| Our expertise (resources, network, knowledge) | 3 | 3 | 4 | 3 |
| **Total** | **11** | **11** | **11** | **8** |

**Choice:** start with **regional insurers, P&I clubs and marine brokers**, who share the same need and use the same report. Ports and the Border Police (with Kinéis on the Danube) are the second segment.

---

## 3. Problem

### Customer problems

Team scores from 1 (low) to 5 (high).

| Customer problem | Important | Tangible | Unsatisfied | Lucrative | **Total** |
|---|---|---|---|---|---|
| Can't tell a jamming victim from a deliberate spoofer | 5 | 4 | 4 | 5 | **18** |
| AIS-only screening misses ships that fake their position | 5 | 4 | 3 | 5 | **17** |
| False alarms make them refuse innocent clients | 4 | 4 | 4 | 4 | **16** |
| Existing tools are built for global coverage, not one regional sea | 3 | 3 | 4 | 3 | **13** |

### Evidence

- **Jamming is an area problem.** Windward reports the Black Sea accounted for 30% of the GPS jamming it observed worldwide in Q3 2026, and describes jamming as an area-level event that corrupts the position of every ship in the zone.
- **Victims and liars look the same.** Windward: a ship that goes dark in a jammed corridor produces "a record that looks the same as a deliberate blackout."
- **Insurers must screen.** The Swedish Club (P&I) states that "all voyages and counterparties are screened on a rolling basis."
- **AIS alone is not enough.** The International Group of P&I Clubs says AIS monitoring alone cannot ensure sanctions compliance and should be combined with other data, including satellite imagery.
- **Innocent owners get accused.** The UK P&I Club warns that false AIS data can lead to innocent owners being "accused of sanctions evasion."
- **The sanctions risk is real.** The EU's 19th package (October 2025) brought the list of shadow-fleet vessels to 557, banned from port access and from receiving services, and added a reinsurance ban.

---

## 4. Value proposition

### Value Proposition Canvas

| Customer side | | Our side | |
|---|---|---|---|
| **Jobs** | Screen vessels and voyages before cover, at renewal, and during the policy | **Products** | Vessel risk report per voyage; watchlist with alerts |
| **Pains** | False alarms from jamming; missed spoofers; fines and reputational damage; lost clients | **Pain relievers** | Victim vs liar verdict using neighbouring ships; radar check of the real position; plain-language reason |
| **Gains** | Fast, defensible decisions; fewer manual investigations; evidence for the file | **Gain creators** | PDF report with evidence and data limits; vessel history; outcome feedback that improves the rules |

### Differentiation and USP

| | Windward / Kpler / Pole Star | Carpathum Grid |
|---|---|---|
| Coverage | Global | Black Sea specialist |
| Target customers | Global platforms for many industries | Regional insurers, P&I clubs, brokers |
| Evidence | AIS analytics; some also use commercial satellite imagery and RF data | AIS neighbour comparison + open Copernicus Sentinel-1 radar |
| Jamming vs spoofing | Addressed in analysis (e.g. Kpler, Windward) | The core verdict of every report, with explanation |
| How it is sold | Platform access | Per-voyage report, optional subscription |

**USP:** *"We tell a jamming victim from a liar for every Black Sea voyage, with open, checkable radar evidence, sold per report."*

### MVP checklist

| Feature | Importance | In hackathon MVP? |
|---|---|---|
| Vessel lookup and 90-day event timeline | Critical | Yes |
| Victim vs liar verdict (neighbour comparison) | Critical (USP) | Yes |
| Sentinel-1 radar check at suspicious events | Critical (proof) | Yes, for the demo date |
| Risk score and plain-language reason | Critical | Yes |
| PDF export of the report | Secondary | Mock-up |
| Watchlist alerts | Secondary | Later |
| Sanctions list matching | Must-have for sales | Later |
| Kinéis riverbank tripwires (Danube) | Second segment | Live demo with one KIM1 |

---

## 5. Business model

### Revenue streams

| Stream | Who pays | What they get | When it starts |
|---|---|---|---|
| **Per-voyage report** | Marine brokers, charterers, smaller insurers | One vessel risk report: verdict, risk score, evidence, PDF | First product |
| **Subscription** | Insurers and P&I clubs that screen many voyages | A set number of reports per month, watchlist alerts on covered vessels, monthly portfolio report | After the pilot |
| **API access** | Larger insurers, compliance software providers | Verdicts delivered into their own systems | Later |
| **Public-sector licence** | Border Police, Customs (EU-funded pilots) | Monitored area on the Danube, plus a fee per Kinéis ground unit | Second segment |

Prices will be set after customer interviews during the pilot.

### Cost structure

| Cost | Type | Note |
|---|---|---|
| **AIS data licence** | Fixed (subscription to a provider) | Free AIS sources used in the hackathon are for non-commercial use only; selling reports requires a licensed provider |
| **Copernicus Sentinel-1 data** | None | Free and open |
| **Cloud processing and storage** | Variable | Grows with the number of reports |
| **Team** | Fixed | Development, sales and compliance expertise |
| **Kinéis units and connectivity** | Variable, per unit | Only for the public-sector segment; covered by the per-unit fee |

### Go-to-market

1. **Pilot:** 1–2 Romanian or Black Sea insurers or brokers test the report and give feedback.
2. **Channels:** P&I clubs and broker associations, Constanța maritime community, CASSINI Mentoring network.
3. **Proof:** publish anonymised case studies (victim vs liar examples) to build trust.
4. **Funding:** CASSINI prizes and mentoring, then EU programmes for the public-sector segment.

### Business model test (7 questions)

Team scores from 1 (weak) to 10 (strong).

| Question | Score | Why |
|---|---|---|
| Switching costs | 5 | Vessel history and feedback-tuned rules grow with each customer |
| Recurring revenue | 6 | Subscriptions and watchlists recur; single reports do not |
| Earning vs spending | 6 | Reports are paid on delivery; data licences are paid up front |
| Cost structure | 7 | Radar data is free and open, while commercial satellite imagery is paid |
| Others doing the work | 7 | The EU and ESA fund the satellites; customer feedback improves the rules |
| Scalability | 8 | Software; the same engine works for other jammed seas (Baltic, Eastern Mediterranean) |
| Protection from competition | 4 | Large players could add a similar feature; our advantage is regional focus and transparency |

### Risks

- **Data licensing:** free AIS sources are non-commercial; a paid source is needed before selling.
- **Radar revisit:** Sentinel-1 passes every few days, so not every event has a radar check. Reports state this openly.
- **Liability:** the report supports due-diligence decisions; it does not make legal determinations.
- **Competition:** incumbents may add a similar verdict; we compete on focus and transparency.

---

## 6. Pitch: the 5 P's

- **Problem:** in the Black Sea, GPS jamming makes innocent ships look like sanctions evaders, and real evaders hide among them.
- **Promise:** for every voyage, we tell a victim from a liar, with evidence.
- **Proof:** neighbour comparison plus open Copernicus radar; real Black Sea examples.
- **Profit:** per-voyage reports and subscriptions for regional insurers, P&I clubs and brokers.
- **Passion:** a Bucharest team working on Europe's most jammed sea.

---

## Business Model Canvas

| Block | Carpathum Grid |
|---|---|
| **Customer segments** | Regional marine insurers, P&I clubs, marine brokers and charterers; later ports and Border Police |
| **Value proposition** | Victim vs liar verdict per voyage, with radar evidence and a plain-language reason |
| **Channels** | Direct sales to compliance teams, P&I club and broker networks, web app and PDF reports, later API |
| **Customer relationships** | Pilot, then self-service reports and account-managed subscriptions |
| **Revenue streams** | Per-voyage reports, subscriptions, later API and public-sector licences |
| **Key resources** | Verdict engine, vessel history, Copernicus Sentinel-1 data, AIS data, team |
| **Key activities** | Data processing, rule tuning from outcomes, report delivery, sales |
| **Key partners** | Copernicus / ESA, AIS data provider, Kinéis, CASSINI Mentoring, pilot insurers |
| **Cost structure** | AIS data licence, cloud, team, Kinéis hardware for the public segment |

---

## Sources

- [Windward: How the shadow fleet exploits AIS to evade tracking](https://windward.ai/blog/how-the-shadow-fleet-exploits-ais/) (25 Nov 2026)
- [Windward: Q3 2026 GPS jamming figures](https://windward.ai/?p=59024)
- [Windward: Seven shadow fleet tankers spoof AIS to hide Novorossiysk voyages](https://windward.ai/blog/seven-shadow-fleet-tankers-spoof-ais-to-hide-novorossiysk-voyages/) (4 Nov 2026)
- [International Group of P&I Clubs: Vessel monitoring and P&I insurance](https://www.igpandi.org/article/the-international-group-clubs-discuss-the-importance-of-ships-complying-with-the-requirement-to-use-a-ships-automated-information-system-ais/) (20 May 2020)
- [UK P&I Club: Circular 7/20, Vessel monitoring and P&I insurance](https://www.ukpandi.com/fileadmin/uploads/ukpandi/Documents/uk-p-i-club/news-and-resources/circulars/2020/uk_circular_7-20.pdf) (20 May 2020)
- [The Swedish Club: Sanctions Guidance 2026](https://www.swedishclub.com/uploads/2026/02/Sanctions-and-Due-Diligence-Guidance-for-Members.pdf)
- [Kennedys: Spoofing and jamming, evolving geopolitical risks for marine insurers](https://www.kennedyslaw.com/en/thought-leadership/article/2025/spoofing-and-jamming-evolving-geopolitical-risks-for-marine-insurers/)
- [Kpler: AIS spoofing vs GNSS interference, why the distinction decides the claim](https://www.kpler.com/blog/ais-spoofing-vs-gnss-interference-why-the-distinction-decides-the-claim) (27 Apr 2026)
- [Kpler: From snapshot to signal, how maritime intelligence is transforming underwriting](https://www.kpler.com/blog/from-snapshot-to-signal-how-maritime-intelligence-is-transforming-underwriting-risk-models) (3 Mar 2026)
- [European Commission: EU adopts 19th package of sanctions against Russia](https://finance.ec.europa.eu/news/eu-adopts-19th-package-sanctions-against-russia-2025-10-23_en) (23 Oct 2025)
- [CASSINI: Business Design Playbook](https://www.cassini.eu/hackathons/sites/default/files/2024-11/Business%20Design%20Playbook_update.pdf)
