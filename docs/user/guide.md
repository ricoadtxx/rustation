# RUSTATION user guide

Indonesian version: [panduan.md](panduan.md).

## 1. What RUSTATION does

RUSTATION turns the raw files of a YellowScan UAV LiDAR flight into a point cloud (LAS or LAZ): it computes the trajectory, georeferences the points, optionally adjusts the flight lines against each other and against ground control points (GCP), and optionally colours the points from aerial photos or an orthomosaic.

Supported hardware: YellowScan Qube 640 with the Hesai XT32M2X scanner. Other sensors are not supported.

The application has no accuracy guarantee yet. Check every result against your own control points.

## 2. What you need

- Windows 10 or 11, 64-bit (x86_64).
- A graphics card that supports DirectX 12 or Vulkan, for the 3D view.
- Free disk space for the flight files and the results. A raw flight can be several gigabytes.
- Memory: colouring from photos needs about 2 GB.
- For survey work: GNSS observations of a base station (RINEX) and the base station coordinates.

## 3. Download, check and install

1. From https://github.com/ricoadtxx/rustation/releases download the installer `rustation-<version>-setup.exe` and the file with the same name ending in `.exe.sha256`.
2. Open PowerShell in the download folder and run, with the real file name:
   ```powershell
   Get-FileHash .\rustation-<version>-setup.exe -Algorithm SHA256
   Get-Content .\rustation-<version>-setup.exe.sha256
   ```
   The two long codes must be the same (upper or lower case does not matter). If they differ, delete the installer and do not use it.
3. Double click the installer and follow the steps. It installs for your Windows account only and needs no administrator rights. RTKLIB is included.
4. Start **RUSTATION** from the Start menu.

To update, run the newer installer over the old version. To remove the program, use **Settings** > **Apps** in Windows. Projects, results and the program settings stay in both cases.

There is also a version without installation, `rustation-<version>-x86_64-pc-windows-msvc.zip`: check it the same way, choose **Extract All** and start `rustation-gui.exe`. Keep all files together: it needs `rustation.exe` and the `rtklib` folder beside it.

The programs are not digitally signed. Windows SmartScreen may show "Windows protected your PC": choose **More info**, then **Run anyway**, only after the codes matched. On Windows 11, **Smart App Control** may block the programs completely, without a "Run anyway" choice. Tell us if that happens.

## 4. The flight folder

Each flight is one folder:

| In the folder | Needed |
|---|---|
| exactly one `.sbg`, one `.hesai` and one `.ys` file | yes |
| `calibration\LiDAR\` with one `.profile` file | yes, unless you choose your own file in Settings |
| `calibration\Camera\` with one `.camera` file | for colour from photos |
| `EmbeddedCameraPhotos\` with the `.jpg` photos | for colour from photos |
| one base station observation file (`.obs`, or a RINEX file such as `.26o`) | for an own trajectory, unless you choose the file in the app |

Do not rename or edit the raw files.

## 5. Your first project

The application starts in Indonesian. To switch: **Pengaturan** (gear icon, bottom left) > **Umum** > **Bahasa** > **English**. Leave **RTKLIB tools folder (optional)** empty.

Every path field has a **Browse...** button. You can also type or paste full paths (in Explorer, hold Shift, right-click the folder, **Copy as path**), or drag folders onto the window. Dropping a `.sbg`, `.hesai` or `.ys` file adds the folder it is in.

1. On the home screen choose **New project**. In the card that appears fill in **Project name** and **Location** (by default `Documents\RUSTATION`); the line below shows the folder that will be made. Then **Create project**. Later use **Open project**, or click the project's card. Right-click a card, or use its **...** button, to remove it from the list (the folder is not deleted). The date on a card is in UTC.
2. **Output folder (full path)**: by default the folder `output` inside the project folder.
3. Choose the **Add flights** icon on the left and select one or more flight folders (or type them in **Flight folders, one full path per line** and choose **Add**). A warning starting with "Problem:" means a file is missing or appears twice.
4. Make your own trajectory for survey work: select the flight in the left panel, then **Generate SBET (PPK + INS)** (satellite icon on the left). Without it the real-time EKF from the `.sbg` file is used, which is for a quick look only (about 1.7 m height RMSE on one test flight).
   - Page **1. Base**: fill in the base station (section 6).
   - Page **2. Payload**: the GNSS antenna lever arm is read from the `.ys` file. Keep the default **SNR mask** unless you know why to change it; it drops weak satellite signals, for example under trees.
   - Page **3. Export**: the folder that receives the files (by default `<project>\sbet`; the files are named after the flight, and a later run gives `<name>_2.sbet` instead of overwriting) and whether the RTKLIB tools were found. When other flights use the same base, tick **Also make it for the other flights with the same base**. An observation file you choose is used for all of them; with the field empty, each flight uses the file in its own folder, or, when its folder has none, the file of another flight (section 6). The problems and warnings of each flight are listed under its name.
   - **Process SBET**. When it is done, the card **SBET made** offers **Open report**, and the flight uses that SBET. **Cancel** in the wizard drops what you typed.
   - With it, a constant height offset of about 0.2 m was measured on one test flight; the cause is not known yet. For survey heights you therefore need ground control points (strip adjustment plus GCP file, section 8) and independent check points.
5. Already have an SBET (for example from CloudStation or POSPac)? Use **Load SBET...** (the icon below, or the menu of the flight) and choose the `.sbet` or `.out` file. A file that covers less than half of the flight is refused. **Use the .sbg trajectory** in the menu of the flight goes back to the EKF.
6. Optional: **Strip adjustment** (section 8) and **Colouring** (section 9).
7. Choose **Process** (bottom of the left panel; all flights that are not done). A progress window shows the step; **Cancel** stops the run. Flights already done are skipped next time.
8. Click a finished flight to see its cloud in the 3D view. All finished flights of the project are shown together. Its figures are under **Result <name>** (icon below the flight).

### The project file (.rstn)

Each project is saved as `<project name>.rstn` in its project folder. The file holds the settings and the list of flights, not the flight data. On Windows, double click a `.rstn` file to open it in RUSTATION; the application checks this registration every time it starts, for your user account only, and a double click follows the copy that ran last. So extract the zip to a permanent folder first; do not run the application from inside the zip. Set the environment variable `RUSTATION_NO_FILE_TYPE` if you do not want the application to register it. If another program opens it, right click, choose **Open with**, then RUSTATION. You can also drag the file onto the window while the home screen is shown. Projects from an older version (`rustation-project.yaml`) still open; once saved there is a `.rstn` file and the old file is left as it is. Older versions of RUSTATION cannot open a `.rstn` file. Do not open the same project in two windows: the last save overwrites the other. **Do not send this file to anyone**: it holds base coordinates and calibration values.

### The flight before processing

As soon as a flight is selected, its trajectory is drawn in the 3D view, read from the `.sbg` file. No processing is needed. The trajectories of the other flights in the same UTM zone are drawn as dim lines.

A flight whose area is more than 1 km away from the other flights of the project gets a warning with the distance: a folder of another site may have been chosen. When the groups are equally large, for example with only two flights, all of them are marked, because the application cannot know which one is right. A flight in another UTM zone is marked too. Both are only warnings; the flight can still be processed.

Flights added from folders of the same name (for example `Day1\YS-0001` and `Day2\YS-0001`, ignoring case) are named `YS-0001` and `YS-0001_2`, and both get a warning: their files differ only by such an ending. To tell them apart, rename a folder and add it again. In a project with several flights, a flight named like the project also gets a warning: the combined strip report is then named `<project>_combined_strip_report.pdf`. These are warnings only.

- Under the flight in the left panel are its survey lines (J01, J02 ...) and a closed group **Transit** (T01 ...: turns and transit). Click a line there or in the 3D view to show it alone; click it again or press Escape to show all. With a point cloud loaded, only the points of that line stay.
- The **timeline** below the 3D view has a red time marker: click or drag on the time axis, or use the arrow keys (1 second, 10 seconds with Shift). A red dot shows the position on the trajectory. Without a chosen line it shows only the time axis of the whole flight.
- The **Flight info** card at the top right shows the figures of the flight. The bar at the top centre has icons for top view, perspective, fit, ground grid, point colour and point size; point at one to see its name. The bar at the bottom of the window shows what the program is doing.
- Every row of the tree has a menu (the three dots or a right click). The menu of a flight loads an SBET, goes back to the `.sbg` trajectory, opens the trajectory report, opens its result folder or removes it from the list. The menu of the project has **Open project folder**, **Output folder...** and **Add by folder path...**. In that last card, **Browse...** adds folders to the list and **Add** imports them. The output folder changes only when you press **Save**. The icons below the selected flight are process again, result, strip adjustment result and open result folder.

#### Choosing and editing lines

- **Which lines are processed.** While strip adjustment is off: if you changed the range of at least one survey line, **only the changed lines** are processed; if none was changed, all survey lines are. The tooltip of **Process** names the selected flight and the lines taken; the status bar says it after a range change. A finished flight needs **Process again** before the change is used. With strip adjustment, the lines checked in its dialog are processed (section 8). An older project with unchecked lines now processes all its lines while strip adjustment is off.
- **Only the points inside the processed lines are written to the point cloud.** Turns and transits are left out unless you make them survey lines (menu of the line: **Make survey line**). **Make transit** takes a line out, and **Back to automatic** undoes the change.
- Each survey line of the selected flight's trajectory has its own colour, also on its icon in the flight list (repeating after 8 lines; fainter when it will not be processed); turns and transits are grey. A transit made a survey line is coloured too, and the lines after it change colour because their numbers change.
- Click a line: the timeline shows that line with some time on either side. Drag a handle at either end to change its start or end, or drag the middle to move the whole range. The magnet icon switches snapping to line borders off and on. With the keyboard, focus a handle and press the arrows (0.1 second; 1 second with Shift). The **Reset line** icon brings back the automatic range, **Show all** returns to the whole flight.
- After the processed lines or a range change, the old result is marked as out of date and a **Process again** icon appears below the flight. Until then the J numbers in the old point cloud may differ from those on the timeline.

The trajectory drawn is the real-time solution of the sensor, so a result made with your own trajectory (PPK) can sit slightly beside it.

Calibration files are chosen under **Settings** (gear icon) > **LiDAR** and **Camera**. Usually nothing has to change: the file in the flight folder (marked **Default**) is used automatically. Click a file in the list, or **Choose file...**, to use another one; it then applies to all flights of the project. When the flight folder holds several files, click one. To replace values, open **Change values by hand (advanced)** and choose **Typed values** or a YAML override file. Typed LiDAR values replace the mounting of all beams; fill all six or none. Changes in Settings take effect only after **Save**.

On the home screen, without an open project, the file you choose on the same pages is remembered by the application and used by every **new** project, also when its flight folders hold calibration files of their own. Existing projects do not change. **Clear the choice** goes back to the automatic file. The location of the file is remembered, so choose it again after moving it.

The settings apply to the whole project. In a dialog, **Settings for** lets you give one flight its own colouring. The trajectory is always set per flight (Generate SBET or Load SBET). After a change, **Process again: <name>** appears; the old result is kept.

**Settings** > **General** > **Remove outlier points when processing** (needs an open project) is on by default and takes effect after **Save**. Isolated points, such as echoes far below the ground or above the surface, are left out of the result, so the 3D view and the export are both clean. Dense false clusters, such as a flock of birds or multipath groups, stay. Sparse far edges of the swath can lose points. The raw data is untouched, and processing takes longer because the raw file is read once more. Flights processed before, or with the other choice, show **Process again**.

The result folder also holds `<flight>_view.las`, a smaller copy used only to show the result quickly in 3D. You may delete it; the application then reads the full file.

### Past flights

The home screen has a second tab, **Past flights**. Press **Add data folder** and choose a folder that holds old flights. RUSTATION looks for flight folders up to 3 levels below it (at most 5000 folders per scan; it says so when that limit is reached) and lists them newest first, with the date and time in UTC, the size, whether an SBET or LAS/LAZ file lies in the flight folder, and the recent projects that already contain it. The search field filters the list. Check the flights you want and press **Add to project**, then choose a recent project or **New project**. Removing a data folder from the list, or anything else on this tab, never changes files on disk.

### Looking at a calibration

Beside the list, the pages **LiDAR** and **Camera** show what the chosen file holds: name, calibration date, boresight and lever arm, the per-beam table, and the camera intrinsics. Digits in file names and serial numbers are hidden. Calibration values are sensitive: take care with screenshots.

## 6. Base station coordinates

A wrong value here shifts the whole result. Check each field.

- **Latitude** and **Longitude** (WGS84): decimal degrees, or degrees, minutes and seconds. South latitude and west longitude are negative, or end with the letter S or W (Indonesian letters: U north, S south, T east, B west). Use a decimal point.
- **Benchmark name**: optional, for your own records; saved in the project and shown in the SBET report. While it is empty the field shows the name of the base file.
- **Height (metres)** and its type (choose from the list):
  - **Ellipsoid height**: the height GNSS gives.
  - **Orthometric height**: height from mean sea level. You then also need the geoid N: **Take the geoid N from the .sbg file**, or **Type the geoid N** (ellipsoid height minus orthometric height).
    Use the N of the same geoid model your orthometric height was made with. The value in the `.sbg` file is the sensor's own model at the flight area: use it only for a base within a few kilometres of the flight.
- The position is that of the **ground mark**.
- **Antenna height**: the vertical distance from the ground mark to the antenna. Always type it. Type 0 only if your coordinates are already at the antenna. The app compares it with the height in the RINEX header and says whether they are the same; a difference is a warning, and your typed height is used. **Antenna height measured to** is the ARP.
- **Base observations (RINEX)**: leave empty to use the only one in the flight folder. The field shows which file that is. When the flight folder has none, **Generate SBET** looks in the folders of the other flights of the project and takes a file that covers the whole flight and whose header position is within 30 km of it. The field and the line under it name the file and the flight folder it comes from; each new run looks again. When more than one file fits, choose one yourself. **Process** does not search other folders. The line at the bottom of the window warns when there is none or more than one, or its observations do not cover the whole flight.
- **Datum**: hover over an entry to see what it is. A note for you, saved in the project. Nothing is transformed; the point cloud is in the datum of the coordinates you typed.
- You can paste `latitude, longitude` or `latitude, longitude, height` into the latitude field; longitude is replaced too, and the height as well; if the paste has no height, the height is emptied so that two stations are never mixed.

The typed position is compared with the approximate position in the RINEX header. A latitude or longitude with the opposite sign stops processing when the flight area confirms the mistake; otherwise it is a warning. More than 1 km away, or exactly equal to the header position, gives a warning. Warnings appear at the bottom left of the window (the most important first; hover to see all). The baseline to the flight area is shown beside the longitude, in red above 30 km.

If the base is more than 100 km from the flight, processing stops and names the likely mistake (sign of latitude or longitude, or the two swapped).

## 7. GCP file

A plain text file, at most 1 MiB. The first line is `ID X Y Z`. Then one point per line, separated by spaces or tabs, with a decimal point. A point name must not contain spaces:

```text
ID X Y Z
<name> <easting> <northing> <ellipsoid height>
```

X and Y are UTM (WGS84) easting and northing in the same zone as the output. Z is the **ellipsoid** height, not the height above sea level.

## 8. Strip adjustment and GCP

Select the flight, then open **Strip adjustment**.

- **Flight lines**: check the lines to include (**All**, **None**). These checkboxes count only for runs with strip adjustment; unchecked lines are then left out of the point cloud. At least 2 lines are needed.
- **Use GCPs** (optional): choose the file; the number of points read is shown. The first line of the file must be exactly `ID X Y Z`.
- **Use strip adjustment** (at the top) switches it on or off. **Run** always switches it on, stores, and processes that flight at once. **Save** only stores what is shown. The adjustment matches the heights of overlapping lines and corrects the sensor boresight, so processing takes about twice as long. Only height effects are modelled.
- **Method** (below the switch): **Robust** (default) is for areas with many lines. **Precise** also corrects height errors that change along a line, about every 10 seconds, for corridors with a few long lines. With little overlap Precise can follow real terrain or noise less safely, so check the result with the figures.
- **Scan angle limit** (in the same dialog): write only points within this angle. Leave empty for all.
- Strip adjustment, GCPs and the scan angle limit apply to the whole project. **Remove correction** unticks the adjustment (press **Save** to keep that); no file is deleted.
- Without strip adjustment the GCPs only check the cloud. With it they also shift its height, so the GCP RMSE is then **not** an independent accuracy check. Keep some check points out of the file and verify them yourself in your GIS or CAD software.

When it has finished, the icon **Strip adjustment result: <name>** appears under the flight. The dialog shows the figures before and after, a table per line, and buttons to open or save the PDF report. A result made by an earlier version has an HTML report, which is still offered. The report has the same sections with and without GCPs: main measures, project summary, strip misadjustment (all and per strip, before and after), ground control points, and terms. It does not print the corrections.

**Several flights.** When the project has two or more flights, the application solves their strip adjustment together by itself; there is nothing to choose. Running one of them processes all of them again, because their corrections change. The strip adjustment dialog lists them. A flight that overlaps no other, or lies in another UTM zone, is adjusted on its own and has only its own report. The combined report is written to `<project>\strip_adjustment\<project name>_strip_report.pdf` (with several groups `_strip_report_1.pdf`, and so on) and can be opened from the result dialog. A flight that could not be adjusted is marked as failed with the reason; the others are finished. Adding or removing a flight marks the earlier results as out of date.

## 9. Colouring

Open **Colouring**, choose the **Source of the point colour**, then click **Run**. The result is shown in colour in 3D.

- **Settings for** = **Whole project**: every flight that needs it is processed one after the other, that is, each one that is not finished or whose result was made with other settings or lines. The list on the page says for each flight: will be processed, up to date (skipped), no colour, or what is wrong. A flight with a problem is left out and the others still run. Flights that are adjusted together (strip adjustment) run together, or are left out together.
- **Settings for** = one flight: only that flight is processed again.

- **No colour** (default).
- **Aerial photos of the flight**: needs the photos and one camera calibration file (`.camera`). Leave the fields empty to use `EmbeddedCameraPhotos` and the file in `calibration\Camera` of the flight. **Photo latency** is 0.25 seconds when empty. The photos must have the image size of the calibration. Use the complete original `.jpg` set, none deleted. If the photos are kept outside the flight folder, set their folder in each flight's own colouring settings.
- **Orthomosaic (GeoTIFF)**: an RGB GeoTIFF, 8 or 16 bit, in the **same UTM zone (WGS84)** as the output. With **Whole project** one file colours all flights, so it must cover the area of all of them; points outside it stay without colour (black). For a flight with a file of its own, choose that flight in **Settings for**.

Limits:

- No occlusion handling yet: roofs and tree crowns can colour the ground below them.
- No blending or colour correction between photos.
- Points no photo sees, or outside the orthomosaic, are black.
- The whole orthomosaic is held in memory; the limit is 4 GiB after decompression. Reduce the resolution or cut the file if it is larger.
- Coloured processing takes clearly longer.

## 10. Reading the result

Each run makes a new folder `<output>\<flight name>\` (then `<name>_2`, and so on); earlier results are never overwritten. It holds `<name>.laz`. With an own trajectory also `<name>.sbet`, its report `<name>_sbet_report.pdf` (it contains the base station coordinates), the accuracy file `<name>_smrmsg.out` and the working folder `<name>_ppk` (it holds the base position). With typed calibration values also `<name>_overrides.yaml` (calibration values). With strip adjustment, `<name>_adjust.txt` (the corrections, which are calibration values) and the strip adjustment report `<name>_strip_report.pdf` are moved to `<project>\strip_adjustment\`, named like the result folder (`<name>_2_...` for a later result); if they cannot be moved they stay beside the cloud. An SBET made with **Generate SBET** and its companion files go directly into `<project>\sbet\`. Results of earlier versions stay where they are and still open. Do not share `<name>_ppk`, `<name>_overrides.yaml` or `<name>_adjust.txt`.

Coordinate system of the point cloud: **UTM WGS84**, zone chosen from the flight, heights are **ellipsoid** heights. If your project uses orthometric heights or another datum, convert in your GIS or CAD software.

Figures under **Result**:

| Figure | Meaning |
|---|---|
| `points_written`, `crs` | number of points and EPSG code |
| `rover_l1_obs_masked_pct` | share of the rover L1 observations with an SNR below the mask, including low satellites that are not used anyway |
| `ppk_fix_pct` | share of GNSS epochs with a fixed solution; a low value means a weak trajectory |
| `sep_h_rms_m`, `sep_v_rms_m` | difference between the forward and the smoothed solution; smaller is better |
| `sigma_h_mean_m`, `sigma_v_mean_m` | the filter's own estimate of position uncertainty, not a measured accuracy |
| `strip_before_rmse_dz_m`, `strip_rmse_dz_m` | height mismatch between lines before and after adjustment |
| `gcp <n>: points ... dz_m`, `gcp_rmse_dz_m` | cloud height minus GCP height; `none` means too few points near the GCP |
| `gcp_used`, `adjust_gcp_used` | number of GCPs with enough points (at least 5 within 0.5 m) for the check, and for the height tie of the strip adjustment |
| `points_colored`, `points_uncolored` | with colouring: how many points got a colour |

After every run with a GCP file, check `gcp_used` and, with strip adjustment, `adjust_gcp_used`: both must be above 0 and equal the number of points in the file. A GCP with too few points around it is left out without an error. 0 usually means a wrong UTM zone, swapped X and Y columns, or points outside the flown area; with `adjust_gcp_used: 0` the height was **not** tied to any GCP.

The 3D view shows the results of all finished flights of the project together. The limit of 5 million shown points is shared between them. Flights in another UTM zone than the selected one are not shown with it. Height differences between flights are corrected only by strip adjustment. While one line is shown alone, the other flights are hidden.

In the 3D view the icons at the top are **Top view**, **Perspective**, **Fit** and **Ground grid**, followed by the point colour menu (height, intensity, flight line, return number or RGB) and the point size menu (automatic, 1 px or 2 px). Click a line to show it alone; **Show all** on the timeline restores.

### Export to LAS or LAZ

**Export LAS/LAZ** (icon at the bottom left, above Settings) writes the results of finished flights into a folder you choose, as LAS or LAZ. Tick the flights, pick the format and the target folder, then **Export**. Existing files are kept unless you tick **Overwrite existing files**. The original results are not changed. A LAS file is several times larger than the LAZ file.

With two or more flights ticked, **Merge into one file** writes them as a single LAS or LAZ file, named `<project>_merged` unless you change the name. Merging only puts the points together: differences in height between flights are not corrected. Flight line numbers of the second and later flights are shifted so that lines stay distinct. Coloured and uncoloured results, or different UTM zones, cannot be merged.

## 11. Common problems

| What you see | What to do |
|---|---|
| "Problem: the .ys file is missing" (or `.sbg`, `.hesai`), or "more than one" | The flight folder must hold exactly one of each. |
| "Processing program not found" | `rustation.exe` must be beside `rustation-gui.exe`. Install the program again, or extract the whole zip again. |
| RTKLIB tools not found | Keep the `rtklib` folder beside the programs, and leave the RTKLIB folder setting empty. |
| "Complete the settings first" | See the message with it and the messages under the fields. |
| Base position more than 100 km from the flight | Check the sign of latitude and longitude and that they are not swapped. |
| Antenna height missing in the RINEX header | Open **Generate SBET** and type the antenna height. |
| No base observation file, or more than one | Choose the file in **Base observations (RINEX)**. |
| "the first line must be exactly: ID X Y Z" | Correct the GCP file (section 7). |
| Orthomosaic refused because of its coordinate system | Export it in the UTM WGS84 zone of the output (the message names both EPSG codes). |
| Photo colouring stops on event and photo counts | The number of photos does not match the camera events in the `.sbg` file. Check that no photo was deleted or added. |
| "interrupted, run again" | The run was cut off. Choose **Process**. |
| Unfinished folders reported in the output folder | RUSTATION does not delete them. Check them, then delete them yourself. They can hold the base position. |

## 12. Command line

`rustation.exe` does the same work without the window. In PowerShell, in the unpacked folder:

```powershell
.\rustation.exe --help
.\rustation.exe info <flight_folder>
.\rustation.exe ppk <flight_folder> -o out.pos --base-llh <lat,lon,h>
.\rustation.exe sbet <flight_folder> -o out.sbet --base-llh <lat,lon,h>
.\rustation.exe process <flight_folder> -o out.laz --trajectory out.sbet
.\rustation.exe convert out.laz -o out.las
```

`convert` rewrites a point cloud made by RUSTATION as LAS or LAZ (chosen by the extension of `-o`) without changing its points or coordinate system. It refuses to replace an existing file unless you add `--overwrite`; `--progress` shows percentages. A LAS file is several times larger than the LAZ file, so check the free disk space.

`rustation merge a.laz b.laz -o both.laz` writes several results into one file. It does not correct differences between flights, and it shifts the flight line numbers (`point_source_id`) of the second and later inputs; the report lists each shift. `--overwrite` and `--progress` work as for `convert`.

`sbet` also writes `out_sbet_report.pdf` next to `out.sbet`: an overview page, imported data, processing settings, datum, base station, IMU status, a pie chart of the solution types, accuracy and separation tables, graphs of attitude, velocity, position and INS quality, pictures of the track, and the exported files. A green **Valid** or **Good** label means only that the IMU data has no gap over 50 ms and that the GNSS observation files cover the trajectory; an amber **Check** means one of these is not so, and `-` that it could not be checked (for example a RINEX 2 base file). It does not judge accuracy. **The report contains the base station coordinates**, so check before you share it. The track and height are drawn relative to the start, but together with the base coordinates the graphs can reveal where the flight took place. It holds no lever arm or input file names. Its accuracy figures are the filter's own estimate, not measured accuracy. `--base-name <text>` puts a benchmark name in the report.

The report also has pages per satellite: the number of satellites tracked, used and fixed (all, then per constellation); for the rover and the base station the pseudorange, carrier phase, signal strength and Doppler of each satellite; elevation, azimuth and dilution of precision (DOP, computed with one receiver clock). RTKLIB records only satellites that pass its L1 check, so one used on L2 only (weak L1) is missing: used and fixed counts can be low and DOP high. A file that cannot be read, such as a RINEX 2 base file, only leaves its part out. Together with the base coordinates these graphs can reveal where you flew, so treat the report like flight data.

Useful options of `process`: `--gcp <file>`, `--adjust`, `--strips`, `--zone <for example 48S>`, `--scan-angle <deg>`, `--remove-outliers` (leaves isolated points out; in the application this is on by default), `--lines <file>` (own survey lines, one `<start> <end>` per row in GPS seconds since 1980-01-06; only returns inside them are written; not with `--from`/`--to`), `--calib <folder|.profile>`, `--overrides <yaml>`, `--color` (with `--photos`, `--camera-calib <folder|.camera>`, `--photo-latency`), `--ortho <file.tif>`, `--progress`. Options of `ppk` and `sbet`: `--base-obs`, `--base-height ellipsoid|orthometric` with `--geoid-n <metres>|sbg`, `--base-ant-h <metres>|header`, `--snr-mask <dB-Hz>|off`; `sbet` also `--progress`. Put quotes around paths that contain spaces.

Strip adjustment over several overlapping flights takes four steps with one work folder. Use the same `--gcp` file and options for every flight, and name the files of a flight with the same `<name>`.

1. For every flight: `rustation process <flight> --ties <work>\<name>.ties`.
2. `rustation adjust <work>` (`--method robust|precise`) writes `<work>\<name>_adjust.txt` for every flight it could adjust.
3. For every such flight: `rustation process <flight> -o <out.laz> --apply-adjust <work>\<name>_adjust.txt --before <work>\<name>.ties --ties <work>\<name>.after.ties`.
4. `rustation adjust-report <work> --name <project>` writes the combined report into the work folder.

The `.ties` files are temporary and hold positions: do not share them.

## 13. Known limits

- Windows only. Only the Qube 640 with the XT32M2X.
- Accuracy thresholds against reference software and control points are not set yet; no figure is promised.
- Under dense forest the PPK fix rate may drop.
- With an own trajectory a constant height offset of about 0.2 m was measured on one test flight, cause not known yet. Survey heights need GCPs (strip adjustment plus GCP file) and independent check points.
- The antenna phase centres of base and rover are not modelled; this can shift heights by about 5 to 15 cm.
- One UTM zone per flight; the Norway and Svalbard zone exceptions are not applied.
- An own trajectory for a flight that crosses the GPS week boundary is not supported.
- Do not open the same project in two windows.

## 14. Reporting a problem

Open an issue at https://github.com/ricoadtxx/rustation/issues. The issues are **public**.

Send: the version (`.\rustation.exe --version`), your Windows version, the steps you took, and the error text.

Do **not** send: flight files, photos, orthomosaics, calibration files or their names, GCP files, the project file `.rstn` or `rustation-project.yaml` (it holds base coordinates and calibration values), result folders (including `_ppk`, which holds the base position), `_adjust.txt`, `_overrides.yaml`, or screenshots that show a map, coordinates, client names or folder paths. Remove folder paths, client names, dates and the EPSG code from text you copy.

## Licences

RUSTATION is free software under GPL-3.0 (`LICENSE`). Source code: https://github.com/ricoadtxx/rustation, at the tag of your version. The `rtklib` folder holds RTKLIB-EX 2.5.1 (BSD 2-clause, `LICENSE-RTKLIB.txt`). Licences of the other components: `THIRD-PARTY.html`.
