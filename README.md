# Carpathum Grid

> **Proof of innocence for ships operating in jammed and spoofed seas.**

## 1. What

**Carpathum Grid** is a per-voyage verification engine that tells innocent vessels apart from deliberate sanctions evaders.

When a ship's track jumps or vanishes due to electronic interference, our platform cross-references spaceborne radar imagery, real-time tracking, and regional ground measurements to produce an audit-ready **Clean Voyage Evidence Pack**.

## 2. Who

We are a 7-person technical and business team formed at the **12th CASSINI Hackathon in Bucharest** (Challenge #3).

Based in Romania, our team works directly near critical Black Sea maritime corridors alongside regional research partners in satellite navigation, radar processing, and maritime safety.

## 3. Why

GPS jamming and spoofing have made ocean tracking unreliable.

* **For Shipowners:** A distorted GPS track makes an innocent vessel look like a sanctions evader. This can lead to cancelled insurance policies, frozen bank payments, delayed cargoes, and rejected claims worth millions.

* **For Insurers:** Strict liability laws (such as UK oil price-cap rules and EU sanctions) carry fines of up to £1m per breach. Insurers cannot afford to blindly trust corrupted AIS data or wrongly penalize legitimate clients.

We build Carpathum Grid to provide the clear, defensible evidence both sides need to keep legitimate trade moving safely.

## 4. Where

Our primary operational focus is on contested European maritime zones:

* **The Black Sea**

* **The Danube Delta & River Outlets**

* **The Baltic Sea**

## 5. When

* **Nov 2026:** Launched as a functional prototype at the 12th CASSINI Hackathon with Baltic demonstration data.

* **2027 Horizon:** Installation of dedicated coastal interference receivers in Constanța and Sulina, expanding live verification API coverage across the Black Sea.

## 6. For whom

* **War-Risk & Hull Underwriters:** To price per-voyage risk accurately and handle claims with clear evidence.

* **P&I Club Compliance Officers:** To satisfy strict liability and sanctions attestation requirements.

* **Shipowners & Managers (DPAs):** To defend their vessels against false flags, cleared payments, and voided insurance policies.

* **Marine Brokers:** To deliver verified voyage compliance packs alongside policy quotes.

* **Maritime Authorities:** To access ground-truth interference maps across coastal waters.

## 7. Unique points

1. **Victim Certification:** Competitors highlight anomalies; we are the only platform built to explicitly prove a vessel was a *victim* of external spoofing.

2. **Published Error Rates:** Every verdict includes a transparent error margin and confidence score, making our reports usable in legal and insurance disputes.

3. **Ground-Truth Black Sea Measurements:** We measure real-world interference on-site via local coastal stations in Constanța and Sulina, rather than relying solely on global statistical models.

4. **Automated Sanctions Compliance:** Generates full price-cap attestation and identity checks (catching fake IMO numbers and fake flags) in under a minute.

## 8. Problem

Electronic warfare and regional GPS interference cause ships to show up in locations they never visited (such as fake port calls inside restricted zones).

Existing maritime analytics platforms treat all track anomalies as "high risk," forcing innocent shipowners to hire expensive legal teams to reconstruct voyages after payments or coverage are already frozen. Meanwhile, actual sanctions evaders exploit this chaos to hide inside the noise.

## 9. How

Carpathum Grid runs a 6-step multi-sensor verification process:

```
flowchart TD
    A[1. Ingest Vessel AIS Track] --> B[2. Check Sentinel-1 Radar Image at Exact Time]
    B --> C[3. Overlay Aircraft GPS Interference Map]
    C --> D[4. Execute Spatial Neighbour Test]
    D --> E[5. Validate IMO Register & Sanctions List]
    E --> F[6. Issue Graded Verdict & PDF Evidence Pack]
```

1. **Track Analysis:** We record continuous vessel position data (AIS).

2. **Radar Correlation:** We search Copernicus **Sentinel-1 SAR** radar imagery to confirm the ship's physical position at the exact satellite pass time.

3. **Interference Mapping:** We map active GPS jamming zones using real-time aircraft position quality data (ADS-B).

4. **Neighbour Test:** We check whether nearby vessels suffered identical track distortions at the exact same moment.

5. **Identity & Flag Check:** We verify the vessel's official IMO number, flag status, and insurer against active sanctions registers.

6. **Verdict Generation:** We issue a clean, downloadable evidence report stating whether an anomaly was caused by third-party interference or deliberate evasion, complete with confidence scores and model version stamps.

### Data Sources & Standards

* **Copernicus Sentinel-1** C-band SAR Imagery (European Space Agency)

* **Galileo OSNMA** Authenticated Signals

* **Terrestrial & Satellite AIS** Feeds

* **ADS-B Aircraft Quality Data** (adsb.lol / OpenSky Network)

* **Official IMO & EU/UK Sanctions Registers**

## 10. What if (The Risks)

* **What if incumbents copy the feature?**
  * *Mitigation:* Competitors use global statistical noise filters. Our moat rests on physical ground-truth hardware in Constanța/Sulina, published transparent error rates, and direct owner-side exoneration tools.

* **What if a verdict leads to a legal dispute or defamation claim?**
  * *Mitigation:* Reports issue probability-graded evidentiary verdicts rather than definitive legal findings, backed by clear liability disclaimers, human sign-off on ambiguous cases, and Tech E&O insurance.

* **What if commercial data APIs alter their terms or pricing?**
  * *Mitigation:* The core stack relies on open EU infrastructure (Copernicus, Galileo OSNMA, regional Baltic feeds). Commercial AIS APIs are used strictly as secondary verification layers.

## 11. What is next (Roadmap & Scaling)

* **Q1 2027 (Validation & Pilots):** Conduct 15 customer discovery interviews and sign 2 paid pilot agreements with war-risk brokers and underwriters.

* **Late 2027 (Black Sea Ground-Truth):** Deploy local coastal receivers in Constanța and Sulina; publish our open methodology page and benchmarked error rates.

* **2028 (Enterprise & Dual-Use Expansion):** Secure initial P&I Club subscriptions, land first European maritime security contracts, and extend ground-truth monitoring into the Baltic Sea.

* **2029 (OEM Integration):** License the Carpathum Grid verification engine to legacy analytics platforms (e.g., Lloyd's List Intelligence, Pole Star) as an embedded API module.

## 12. What is the outcome (Metrics & Results)

* **Commercial Growth Target:** Progress from €120k revenue in 2027 to €570k in 2028, reaching ~€1.6M ARR by Year 3 across per-voyage packs, subscriptions, government contracts, and OEM licensing.

* **Verification Volume:** Scale from 300 verified voyages in Year 1 to over 1,500 annual voyage certifications by Year 3.

* **Accuracy KPI:** Maintain a false-positive rate under 5% on interference victim classification while delivering 100% compliant price-cap attestation audit trails for European regulators.

---

*Disclaimer: Carpathum Grid provides graded analytical evidence based on multi-sensor verification. Outputs are intended for risk assessment and dispute resolution assistance.*

*Disclaimer: Carpathum Grid provides graded analytical evidence based on multi-sensor verification. Outputs are intended for risk assessment and dispute resolution assistance.*
