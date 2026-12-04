window.YAKOGL_DATA = {
  "figures": {
    "gltest.am62p": {
      "label": "gl_test regression set",
      "board": "am62p",
      "value": "49 / 50",
      "unit": "cases passed; case 20 fails one check",
      "commit": "86d0b482",
      "onMain": true,
      "date": "2026-10-28",
      "source": "tools/cts/RESULTS.md",
      "section": "Common set (stage 2 input)",
      "status": "warn",
      "note": "Run from the same build as the AM62P benchmark below. Case 20 (etc) fails its first check alone: the test wants 3 compressed formats, and the image, which reports ES 3.0, stores 5 (the sRGB ETC2 pair, the intended ES 3.0 list). The test's expectation is stale, not the back end; the case's other 16 checks pass. The 2026-10-20 run at 445c5653 read 50 of 50.",
      "provenance": {
        "kind": "repository",
        "recordCommit": "93ada07490dae879f9fb3903eafb8d66e1ddfc7e"
      }
    },
    "gltest.imx8mp": {
      "label": "gl_test regression set",
      "board": "imx8mp",
      "value": "49 / 49",
      "unit": "cases run passed; case 16 skipped (4x multisampling)",
      "commit": "f87dde43",
      "onMain": true,
      "date": "2026-11-07",
      "source": "tools/cts/RESULTS.md",
      "section": "Common set (stage 2 input)",
      "status": "warn",
      "note": "This run passes every case that was run. Earlier repeated boots expose intermittent failures in cases 10 and 17; the record does not establish that those defects are fixed.",
      "provenance": {
        "kind": "repository",
        "recordCommit": "8737e5a36e6b386340c7f3b5b11b078a32df0865"
      }
    },
    "gltest.pi4": {
      "label": "gl_test regression set",
      "board": "pi4",
      "value": "13 / 13",
      "unit": "cases passed, 0 GPU resets",
      "commit": "87881c78",
      "onMain": true,
      "date": "2026-11-24",
      "source": "tools/cts/RESULTS.md",
      "section": "Common set (stage 2 input)",
      "status": "pass",
      "note": "Run from main 87881c78 (the common set Pi 4 row, tryboot; records/pi4/common-87881c78). The glmark2 figure below is an earlier run.",
      "provenance": {
        "kind": "repository",
        "recordCommit": "80ae1752b51e3807ed05bc1958e7febcf6c3bf34"
      }
    },
    "glmark2.am62p": {
      "label": "glmark2-es2",
      "board": "am62p",
      "value": 489,
      "unit": "score at 800x600; 33 scenes, 0 failed, 0 GL errors",
      "commit": "61b58efb",
      "onMain": true,
      "date": "2026-12-03",
      "source": "tools/cts/RESULTS.md",
      "section": "Common set (stage 2 input)",
      "status": "warn",
      "note": "Main 61b58efb. Per frame: terrain 79.95 ms, shadow 10.58 ms, refract 34.91 ms (terrain is still slow, mostly GL-call time on the CPU). All 33 scene picture values are recorded and compared by value with the recorded reference: 27 of 33 match and 6 differ, all in scenes that move, each within 3 levels of the reference; terrain and refract are not black. 467 was the score at 86d0b482 (2026-10-28), the first main commit with the PowerVR depth-texture fix of #40.",
      "provenance": {
        "kind": "repository",
        "recordCommit": "faef80990104aebada65b99dde9a1e00c5b093dc"
      }
    },
    "glmark2.imx8mp": {
      "label": "glmark2-es2",
      "board": "imx8mp",
      "value": 42,
      "unit": "score at 800x600; 33 scenes, 0 failed, 0 GL errors",
      "commit": "445c5653",
      "onMain": false,
      "date": "2026-10-20",
      "source": "tools/cts/RESULTS.md",
      "section": "Common set (stage 2 input)",
      "status": "warn",
      "note": "Default one-buffer configuration. Re-runs at a917d123 (2026-10-20) and f87dde43 (2026-11-07) read 42 again with all 33 pictures matching; the pictures have not been visually reviewed on the panel. Terrain is 4 FPS, shadow and refract 2 FPS. The texture/mipmap picture change remains unexplained. Extra display-buffer configurations are separate experiments.",
      "provenance": {
        "kind": "pre-publication",
        "recordCommit": "381b0f09e9c8e7b3d437946c888224f12a27b367"
      }
    },
    "glmark2.pi4": {
      "label": "glmark2-es2",
      "board": "pi4",
      "value": 193,
      "unit": "score at 800x600; 33 scenes, 0 failed, 0 GL errors",
      "commit": "445c5653",
      "onMain": false,
      "date": "2026-10-20",
      "source": "tools/cts/RESULTS.md",
      "section": "Common set (stage 2 input)",
      "status": "warn",
      "note": "All 33 scenes recorded; none is black. Terrain is 179.26 ms, shadow 7.32 ms and refract 18.72 ms per frame.",
      "provenance": {
        "kind": "pre-publication",
        "recordCommit": "381b0f09e9c8e7b3d437946c888224f12a27b367"
      }
    }
  }
};
