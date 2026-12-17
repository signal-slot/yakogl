/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * The Cadence DSI host of TI K3 (yakogl,cdns-dsi-j721e;
 * driver/drivers/mipi_dsi/dsi_cdns_rust.c): what it offers besides the
 * mipi_dsi API.
 */
#ifndef YAKOGL_DRV_CDNS_DSI_H
#define YAKOGL_DRV_CDNS_DSI_H

#include <zephyr/device.h>
#include <yakogl_drivers.h>

#ifdef __cplusplus
extern "C" {
#endif

/* MCTL_MAIN_STS and VID_MODE_STS as they stand (reads only), and whether the
 * last attach found the host reset (its TISCI devices seen off before they
 * were turned on again). -ENODEV for a device that is not a ready
 * yakogl,cdns-dsi-j721e. */
int cdns_dsi_host_status(const struct device *dev, struct yd_dsi_host_status *out);

#ifdef __cplusplus
}
#endif

#endif /* YAKOGL_DRV_CDNS_DSI_H */
