/**
 * GENERATED from docs/openapi.json by `pnpm gen:api` (openapi-typescript). Do not edit.
 * The backend generates docs/openapi.json from its route annotations (utoipa).
 */

export interface paths {
    "/api/v1/cars/{id}/commands/{command}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Send one allowlisted command to the car (after the user confirmed it). */
        post: operations["commands_execute"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/commands/log": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** The command audit log, newest first. */
        get: operations["commands_log"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/health": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Liveness and dependency status (no auth). */
        get: operations["system_health"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/auth/login": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Sign in (password mode only); sets the session cookie. */
        post: operations["auth_login"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/auth/me": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Who is signed in (no auth: answers 401 with `auth_mode` when nobody is). */
        get: operations["auth_me"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/auth/logout": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Sign out (clears the session cookie in password mode). */
        post: operations["auth_logout"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/settings": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** TeslaMate settings, app settings and car-control status. */
        get: operations["settings_get_settings"];
        /** Change app settings (currency, heatmap resolution, theme). */
        put: operations["settings_put_settings"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/security": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Privacy & Security: Ultra Secure Mode, Internet Access, Vehicle Controls, View-only mode. */
        get: operations["settings_get_security"];
        /**
         * Change Privacy & Security switches. Loosening (Ultra Secure or View-only off) needs
         *     `confirm: true`; while View-only mode is on, turning it off is the only change accepted.
         *     Not registered when `APERTURE_VIEW_ONLY` locks View-only mode.
         */
        put: operations["settings_put_security"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/map/config": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** The offline basemap, if one is installed. */
        get: operations["system_map_config"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** All cars in TeslaMate. */
        get: operations["cars_list"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/profile": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /** Set the nickname and note of a car (stored by Aperture, never in TeslaMate). */
        put: operations["cars_put_profile"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/garage/summary": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Combined lifetime and last-30-days totals over several cars, and per car. */
        get: operations["garage_summary"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/garage/drives/stats": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Drive statistics over several cars (same rules as the per-car stats). */
        get: operations["garage_drive_stats"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/garage/charges/stats": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Charging statistics over several cars (same rules as the per-car stats). */
        get: operations["garage_charge_stats"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/state": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** The car's live state (MQTT, else the latest database row). */
        get: operations["cars_state"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/summary": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Lifetime totals for the overview. */
        get: operations["cars_summary"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/departure": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** The departure plan ("Time to go"). */
        get: operations["cars_get_departure"];
        /** Save the departure plan (sends nothing to the car). */
        put: operations["cars_put_departure"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/smart-charge": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Smart charge scheduling: settings, plan and status. */
        get: operations["cars_get_smart_charge"];
        /** Change smart charge settings (automation needs `confirm: true`). */
        put: operations["cars_put_smart_charge"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/drives": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Drives of a car, newest first. */
        get: operations["drives_list"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/drives/stats": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Drive totals and per-bucket series. */
        get: operations["drives_stats"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/drives/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** One drive with its GPS path. */
        get: operations["drives_detail"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/charges": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Charging sessions of a car, newest first. */
        get: operations["charges_list"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/charges/stats": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Charging totals and per-bucket series. */
        get: operations["charges_stats"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/charges/networks": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Every session in the window grouped by the network it charged on. */
        get: operations["charges_networks"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/charges/networks/{key}/curve": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Charging curve of one network: power against state of charge, per session and typical, plus a monthly trend. */
        get: operations["charges_network_curve"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/charges/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** One charging session with its samples and cost breakdown. */
        get: operations["charges_detail"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        /** Set (or clear) a session's cost by hand. */
        patch: operations["charges_patch"];
        trace?: never;
    };
    "/api/v1/drivers": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** All drivers, active first, then by name. */
        get: operations["drivers_list"];
        put?: never;
        /** Add a driver profile. */
        post: operations["drivers_create"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/drivers/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /** Replace a driver profile. */
        put: operations["drivers_update"];
        post?: never;
        /** Delete a driver that has no assignments (deactivate it otherwise). */
        delete: operations["drivers_delete"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/drivers/{id}/clock-in": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Start a driver's shift on a car. */
        post: operations["drivers_clock_in"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/drivers/{id}/clock-out": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** End a driver's open shift. */
        post: operations["drivers_clock_out"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/drivers/assignments": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Assignments overlapping the window, newest start first. */
        get: operations["drivers_list_assignments"];
        put?: never;
        /** Record a finished assignment by hand. */
        post: operations["drivers_create_assignment"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/drivers/assignments/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        /** Delete an assignment. */
        delete: operations["drivers_delete_assignment"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/driver": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Who had the car at an instant. */
        get: operations["drivers_car_driver"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/charges/{id}/price-suggestion": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** The price suggestion for one charging session. */
        get: operations["dcfc_get_suggestion"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/charges/{id}/price-suggestion/accept": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Accept (apply the suggested cost). */
        post: operations["dcfc_accept"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/charges/{id}/price-suggestion/reject": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Reject. */
        post: operations["dcfc_reject"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/charges/{id}/price-suggestion/undo": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Undo an accept or reject. */
        post: operations["dcfc_undo"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/integrations/dcfc": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** DCFC Tracker settings. The key is never returned (only `last4`). */
        get: operations["dcfc_get_settings"];
        /** Change DCFC Tracker settings; save or clear the API key (write-only). */
        put: operations["dcfc_put_settings"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/integrations/dcfc/test": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Validates the configured key with `GET /usage` (not counted against the quota). */
        post: operations["dcfc_test"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/integrations/dcfc/status": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Background sync status. */
        get: operations["dcfc_status"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/integrations/dcfc/sync": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Starts a run now (in the background) and returns 202 with the status. */
        post: operations["dcfc_sync"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/ai/settings": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Ion settings, providers and this month's usage. Keys are never returned. */
        get: operations["ai_get_settings"];
        /** Change Ion settings; save or clear a provider key (write-only). */
        put: operations["ai_put_settings"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/ai/chat": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Ask Ion. Answers as `text/event-stream` (events `start`, `delta`, `tool`, `proposal`,
         *     `done`, `error`; see docs/API.md "Ion").
         */
        post: operations["ai_chat"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/ai/conversations": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Recent Ion conversations. */
        get: operations["ai_list_conversations"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/ai/conversations/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** One conversation with its messages. */
        get: operations["ai_get_conversation"];
        put?: never;
        post?: never;
        /** Delete a conversation. */
        delete: operations["ai_delete_conversation"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/ai/proposals": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Change proposals (newest first). */
        get: operations["ai_list_proposals"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/ai/proposals/{id}/apply": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Apply a proposal. */
        post: operations["ai_apply_proposal"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/ai/proposals/{id}/dismiss": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Dismiss a proposal. */
        post: operations["ai_dismiss_proposal"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/ai/proposals/{id}/undo": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Undo a proposal. */
        post: operations["ai_undo_proposal"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/ai/audit": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** The AI audit log (tool calls, applies, undos), newest first. */
        get: operations["ai_audit"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/ai/mcp/clients": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** MCP clients (tokens are never returned after creation). */
        get: operations["ai_list_clients"];
        put?: never;
        /** Create an MCP client; the token is shown once. */
        post: operations["ai_create_client"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/ai/mcp/clients/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        /** Revoke an MCP client. */
        delete: operations["ai_revoke_client"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/geofences": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** All geofences with usage stats and tariffs. */
        get: operations["geofences_list"];
        put?: never;
        /** Create a geofence (in TeslaMate's table; in a synced mirror in TeslaMate first). */
        post: operations["geofences_create"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/geofences/impact": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** What a geofence (draft) would match: charges and drive ends. Changes nothing. */
        post: operations["geofences_impact"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/geofences/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /** Update a geofence. */
        put: operations["geofences_update"];
        post?: never;
        /** Delete a geofence. */
        delete: operations["geofences_delete"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/geofences/{id}/copy-to-teslamate": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Copy an Aperture-only geofence to TeslaMate (synced mirror only); adopts TeslaMate's id. */
        post: operations["geofences_copy_to_teslamate"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/geofences/{id}/recalculate-costs": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Recalculate session costs in a geofence from its pricing. */
        post: operations["geofences_recalculate"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/geofences/{id}/tariff": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** The geofence's time-of-use schedule. */
        get: operations["geofences_get_tariff"];
        /** Save the geofence's time-of-use schedule. */
        put: operations["geofences_put_tariff"];
        post?: never;
        /** Delete the geofence's schedule. */
        delete: operations["geofences_delete_tariff"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/tariffs/preview": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Preview a schedule: segments and hours per rate. Changes nothing. */
        post: operations["geofences_preview_tariff"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/heatmap": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** H3 energy / efficiency heatmap of a car's drives. */
        get: operations["drives_heatmap"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/insights/settings": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Insights settings (trip detection, CO₂, the comparison car, fuel prices). */
        get: operations["insights_get_settings"];
        /** Change insights settings. */
        put: operations["insights_put_settings"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/insights/fuel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Fuel price status (EIA / ECB, opt-in) and the price in use. */
        get: operations["insights_get_fuel"];
        /** Save or clear the EIA API key. */
        put: operations["insights_put_fuel"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/insights/fuel/sync": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Fetches now in the background (ignores the once-a-day limit).
         *     Fetch fuel prices now (in the background).
         */
        post: operations["insights_sync_fuel"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/insights/battery": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Battery health (capacity trend, degradation). */
        get: operations["insights_battery"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/insights/vampire": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Vampire drain while parked. */
        get: operations["insights_vampire"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/insights/energy": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Where the energy went (driving, parked, climate). */
        get: operations["insights_energy"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/insights/savings": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Savings against the comparison car. */
        get: operations["insights_savings"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/insights/recap": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** A year or month in review. */
        get: operations["insights_recap"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/trips": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Trips (drives joined into journeys). */
        get: operations["insights_trips"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/trips/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** One trip, by the id of its first drive. */
        get: operations["insights_trip"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/vehicle": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** The vehicle profile (decoded VIN, specs, age, warranty). */
        get: operations["vehicle_report"];
        /** Override the delivery date. */
        put: operations["vehicle_put"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/vehicle/recalls": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Open recalls (NHTSA, opt-in). */
        get: operations["vehicle_recalls"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/vehicle/settings": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Vehicle profile settings (NHTSA lookups, opt-in). */
        get: operations["vehicle_get_settings"];
        /** Change vehicle profile settings. */
        put: operations["vehicle_put_settings"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/places/search": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Search the car's own places (geofences, addresses, drive destinations). */
        get: operations["range_places"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/range": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** "Can I make it?": predicted arrival state of charge for one destination. */
        get: operations["range_predict"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/parking/stays": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Parking stays (where and how long the car was parked), newest first. */
        get: operations["parking_stays"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/parking/heatmap": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** H3 heatmap of parked time. */
        get: operations["parking_heatmap"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/parking/spots": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** The most-used parking spots. */
        get: operations["parking_spots"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/parking/settings": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Parking history settings. */
        get: operations["parking_get_settings"];
        /** Change parking history settings. */
        put: operations["parking_put_settings"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/integrations/notifications": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Notification settings. The URL and token are never returned (host / last4 only). */
        get: operations["notifications_get_settings"];
        /** Change notification settings; save or clear the URL and token (write-only). */
        put: operations["notifications_put_settings"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/integrations/notifications/test": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Sends one test message to the configured target (works while disabled, so it can be tried first). */
        post: operations["notifications_test"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/connectivity": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Every vehicle data provider, its status and vehicles. */
        get: operations["connectivity_get"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/connectivity/rivianmate/sync": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Starts a RivianMate sync now (in the background) and returns 202 with the providers. */
        post: operations["connectivity_sync_rivianmate"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/integrations/tesla": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Tesla connection settings. Tokens are never returned (only `last4`). */
        get: operations["tesla_get_settings"];
        /** Change Tesla connection settings; save or clear the token (write-only). */
        put: operations["tesla_put_settings"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/integrations/tesla/test": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Check the token against the selected provider. */
        post: operations["tesla_test"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/integrations/tesla/status": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Background sync status. */
        get: operations["tesla_status"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/integrations/tesla/sync": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Starts a run now (charging history + FSD history) in the background; 202 with the status.
         *     The body is optional.
         */
        post: operations["tesla_sync"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/integrations/tesla/rematch": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Re-match imported sessions to TeslaMate charges. */
        post: operations["tesla_rematch"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/integrations/tesla/sessions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Imported Tesla charging sessions, newest first. */
        get: operations["tesla_sessions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/drives/{id}/fsd": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** FSD miles of one drive. */
        get: operations["tesla_drive_fsd"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/cars/{id}/insights/fsd": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** FSD miles over a period. */
        get: operations["tesla_insights_fsd"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/setup": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** First-run state: what the onboarding needs. */
        get: operations["mirror_setup_status"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mirror": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Data source and mirror sync status. Present in every mode; while no mirror is configured
         *     only `source` is meaningful.
         */
        get: operations["mirror_status"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mirror/sync": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Starts a sync run now (in the background); 202 with the status. 409 `busy` while a run
         *     is active; 404 `not_found` while no mirror is configured.
         */
        post: operations["mirror_sync"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mirror/test": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Dry run against a TeslaMateApi (`/cars` + `/globalsettings`); stores nothing. Upstream
         *     failures are 200 with `ok: false`.
         */
        post: operations["mirror_test"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/mirror/config": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /** Saves the mirror config (after the same test) and switches to mirror mode without a restart. */
        put: operations["mirror_put_mirror_config"];
        post?: never;
        /** Forgets the config saved in Settings and stops syncing; the mirrored data stays. */
        delete: operations["mirror_delete_mirror_config"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/v1/stream": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * `event: state` with a full `LiveEvent` snapshot; initial snapshots for all
         *     known cars are sent on connect. Keep-alive comments every 15 s (Cloudflare
         *     ends idle responses after ~100–125 s).
         * @description Proxy-friendly: `Cache-Control: no-cache` and `X-Accel-Buffering: no` stop
         *     intermediaries (nginx-style proxies, Cloudflare) from buffering, and the
         *     compression layer skips `text/event-stream`.
         */
        get: operations["stream_stream"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
}
export type webhooks = Record<string, never>;
export interface components {
    schemas: {
        AiAuditEntry: {
            /** Format: int64 */
            id: number;
            at: components["schemas"]["Iso"];
            actor?: string | null;
            action: string;
            proposal_id?: string | null;
            kind?: string | null;
            summary?: string | null;
        };
        AiConversation: {
            id: string;
            title: string;
            /** Format: int64 */
            car_id?: number | null;
            model: string;
            /** Format: double */
            spent_usd: number;
            created_at: components["schemas"]["Iso"];
            updated_at: components["schemas"]["Iso"];
        };
        AiConversationDetail: {
            conversation: components["schemas"]["AiConversation"];
            messages: components["schemas"]["MessageView"][];
        };
        AiKeyView: {
            configured: boolean;
            source?: components["schemas"]["KeySource"] | null;
            last4?: string | null;
        };
        /** @description A curated model with its price (USD per million tokens). */
        AiModelInfo: {
            id: string;
            label: string;
            /** Format: double */
            input_usd_per_mtok: number;
            /** Format: double */
            output_usd_per_mtok: number;
            /**
             * Format: double
             * @description Cached-input price; `None` = same as input.
             */
            cache_read_usd_per_mtok?: number | null;
        };
        /** @description `AiProposal` in docs/API.md. */
        AiProposal: {
            id: string;
            kind: string;
            status: string;
            title: string;
            summary: string;
            reason?: string | null;
            before?: unknown;
            after?: unknown;
            target: components["schemas"]["Target"];
            undoable: boolean;
            source: string;
            source_label: string;
            conversation_id?: string | null;
            error?: string | null;
            created_at: components["schemas"]["Iso"];
            applied_at?: components["schemas"]["Iso"] | null;
            expires_at: components["schemas"]["Iso"];
        };
        /** @enum {string} */
        AiProviderId: "anthropic" | "openai" | "gemini" | "local";
        AiProviderView: {
            id: components["schemas"]["AiProviderId"];
            label: string;
            /** @description Fixed host (cloud providers); `null` for Local. */
            host?: string | null;
            key_required: boolean;
            key: components["schemas"]["AiKeyView"];
            /** @description The model Ion uses with this provider. */
            model: string;
            /** @description Curated models with prices (empty for Local). */
            models: components["schemas"]["AiModelInfo"][];
            /** @description Whether `model`'s price is known (else the spend cap cannot count it). */
            priced: boolean;
        };
        AiSettings: {
            enabled: boolean;
            provider: components["schemas"]["AiProviderId"];
            model: string;
            local_url?: string | null;
            effort: components["schemas"]["Effort"];
            /** Format: double */
            monthly_cap_usd: number;
            share_precise_locations: boolean;
            mcp_enabled: boolean;
            providers: components["schemas"]["AiProviderView"][];
            /** @description Keys can be saved from Settings (state dir writable). */
            keys_writable: boolean;
            state_dir: string;
            usage: components["schemas"]["MonthUsage"];
        };
        AiSettingsInput: {
            enabled?: boolean | null;
            provider?: components["schemas"]["AiProviderId"] | null;
            /** @description Model for `provider` (or the current provider when absent). */
            model?: string | null;
            /** @description `""` clears it. */
            local_url?: string | null;
            effort?: components["schemas"]["Effort"] | null;
            /** Format: double */
            monthly_cap_usd?: number | null;
            share_precise_locations?: boolean | null;
            mcp_enabled?: boolean | null;
            /** @description Write-only key for `provider` (or the current provider). Saved to `secrets.age`. */
            api_key?: string | null;
            clear_key?: boolean | null;
        };
        /** @description `{ "error": { "code", "message", "auth_mode"? } }` (OpenAPI component `ApiError`). */
        ApiError: {
            error: components["schemas"]["ErrorDetail"];
        };
        AppSettings: {
            currency: string;
            /** Format: int32 */
            heatmap_default_resolution: number;
            theme: string;
        };
        AppSettingsPatch: {
            currency?: string | null;
            /** Format: int32 */
            heatmap_default_resolution?: number | null;
            theme?: string | null;
        };
        AreaInfo: {
            id: components["schemas"]["EiaArea"];
            label: string;
        };
        /** @description `POST /api/v1/drivers/assignments` body (manual backfill). */
        AssignmentInput: {
            /** Format: int64 */
            driver_id: number;
            /** Format: int64 */
            car_id: number;
            /** Format: date-time */
            start: string;
            /**
             * Format: date-time
             * @description After `start`.
             */
            end: string;
            note?: string | null;
        };
        AssignmentList: {
            items: components["schemas"]["DriverAssignment"][];
        };
        /** @enum {string} */
        AuthMode: "tailscale" | "password" | "none" | "cloudflare_access" | "pangolin" | "proxy_header";
        Automation: {
            available: boolean;
            active: boolean;
            state: string;
            message?: string | null;
            last_command?: components["schemas"]["LastCommand"] | null;
            /** Format: int32 */
            failures: number;
            retry_at?: components["schemas"]["Iso"] | null;
        };
        /** @enum {string} */
        BaseSource: "history" | "car_efficiency" | "default";
        BatteryBrief: {
            /** Format: double */
            nominal_capacity_kwh?: number | null;
            /** Format: double */
            current_capacity_kwh?: number | null;
            /** Format: double */
            health_pct?: number | null;
            /** Format: double */
            degradation_pct?: number | null;
            basis: string;
        };
        BatteryHealth: {
            /** Format: int64 */
            car_id: number;
            /** Format: int32 */
            samples: number;
            /** Format: double */
            baseline_capacity_kwh?: number | null;
            /** Format: double */
            baseline_range_at_100_km?: number | null;
            /** Format: double */
            current_capacity_kwh?: number | null;
            /** Format: double */
            current_range_at_100_km?: number | null;
            /**
             * Format: double
             * @description Usable capacity when new (vehicle spec table), if a spec matched.
             */
            nominal_capacity_kwh?: number | null;
            /** @description `nominal` | `estimate`: what `health_pct` compares against. */
            basis: string;
            /** Format: double */
            health_pct?: number | null;
            /** Format: double */
            degradation_pct?: number | null;
            months: components["schemas"]["BatteryMonth"][];
            /** @description `[unix_ms, capacity_kwh]` */
            points: [
                number,
                number
            ][];
        };
        BatteryMonth: {
            month: components["schemas"]["Iso"];
            /** Format: double */
            capacity_kwh: number;
            /** Format: double */
            range_at_100_km: number;
            /** Format: int32 */
            samples: number;
        };
        /** @description `TeslaBillBrief` in docs/API.md. */
        BillBrief: {
            session_id: string;
            site_name?: string | null;
            /** Format: double */
            total?: number | null;
            currency?: string | null;
            /** Format: double */
            energy_kwh?: number | null;
            fx?: unknown;
            /** Format: double */
            applied_cost?: number | null;
            status: string;
        };
        /**
         * @description OpenAPI: `per_kwh` | `per_minute` (stored as TeslaMate's text column).
         * @enum {string}
         */
        BillingType: "per_kwh" | "per_minute";
        ByLocation: {
            /** Format: int64 */
            geofence_id?: number | null;
            name: string;
            /** Format: int64 */
            sessions: number;
            /** Format: double */
            energy_added_kwh: number;
            /** Format: double */
            cost?: number | null;
            /** Format: double */
            cost_per_kwh?: number | null;
        };
        /** @enum {string} */
        CapacitySource: "profile" | "estimate";
        Car: {
            /** Format: int64 */
            id: number;
            name?: string | null;
            model?: string | null;
            trim_badging?: string | null;
            /** @description Masked: `vehicle::vin::mask` (the full VIN is never returned). */
            vin?: string | null;
            /** Format: double */
            efficiency?: number | null;
            exterior_color?: string | null;
            wheel_type?: string | null;
            free_supercharging: boolean;
            /** Format: double */
            battery_capacity_kwh?: number | null;
            /** @description Which data provider records this car. */
            source: components["schemas"]["ProviderId"];
            /** @description Aperture-owned nickname (`aperture.vehicle_profiles`; never written to TeslaMate). */
            nickname?: string | null;
            /** @description Aperture-owned free-text note. */
            note?: string | null;
            /** @description What the UI shows: nickname, else name, else `Car {id}`. */
            label: string;
        };
        /**
         * @description The allowlistable car commands (`APERTURE_CAR_COMMANDS`).
         * @enum {string}
         */
        CarCommandName: "wake_up" | "charge_start" | "charge_stop" | "set_charge_limit" | "set_charging_amps" | "charge_port_door_open" | "charge_port_door_close" | "auto_conditioning_start" | "auto_conditioning_stop" | "set_temps" | "door_lock" | "door_unlock" | "honk_horn" | "flash_lights" | "set_scheduled_departure";
        /** @description `POST /api/v1/cars/{id}/commands/{command}` body. */
        CarCommandRequest: {
            /** @description Must be `true`: the user confirmed this exact command (400 `confirmation_required` otherwise). */
            confirm?: boolean | null;
            /** @description Typed per command (e.g. `{"percent": 80}` for `set_charge_limit`); unknown keys are refused. */
            params?: {
                [key: string]: components["schemas"]["CommandParam"];
            } | null;
        };
        CarDriver: {
            /** Format: int64 */
            car_id: number;
            /** Format: date-time */
            at: string;
            driver?: components["schemas"]["Driver"] | null;
            assignment?: components["schemas"]["DriverAssignment"] | null;
        };
        CarSummary: {
            /** Format: int64 */
            car_id: number;
            /** Format: double */
            odometer_km?: number | null;
            lifetime: components["schemas"]["Lifetime"];
            last_30d: components["schemas"]["Last30d"];
            last_drive?: components["schemas"]["DriveSummary"] | null;
            last_charge?: components["schemas"]["ChargeSummary"] | null;
        };
        ChargeAdvice: {
            chemistry: components["schemas"]["Chemistry"];
            /** Format: int32 */
            daily_limit_pct: number;
            weekly_full: boolean;
            headline: string;
            detail: string;
        };
        ChargeBucket: {
            start: components["schemas"]["Iso"];
            /** Format: int64 */
            sessions: number;
            /** Format: double */
            energy_added_kwh: number;
            /** Format: double */
            cost?: number | null;
            /** Format: double */
            ac_kwh: number;
            /** Format: double */
            dc_kwh: number;
        };
        /** @description `PATCH /api/v1/charges/{id}` body. */
        ChargeCostPatch: {
            /**
             * Format: double
             * @description The session cost in the app currency; `null` clears it.
             */
            cost?: number | null;
        };
        ChargeDetail: components["schemas"]["ChargeSummary"] & {
            /** @description `[unix_ms, battery_level, charger_power_kw, charger_voltage, charger_actual_current, outside_temp]` */
            samples: (number | null)[][];
            cost_breakdown?: components["schemas"]["SessionCost"] | null;
        };
        ChargeStats: {
            totals: components["schemas"]["ChargeTotals"];
            buckets: components["schemas"]["ChargeBucket"][];
            by_location: components["schemas"]["ByLocation"][];
            soc_start_histogram: components["schemas"]["SocCount"][];
            soc_end_histogram: components["schemas"]["SocCount"][];
        };
        ChargeSummary: {
            /** Format: int64 */
            id: number;
            /** Format: int64 */
            car_id: number;
            start_date: components["schemas"]["Iso"];
            end_date?: components["schemas"]["Iso"] | null;
            /** Format: double */
            duration_min?: number | null;
            place: components["schemas"]["Place"];
            kind?: string | null;
            fast_charger_brand?: string | null;
            /** Format: double */
            energy_added_kwh?: number | null;
            /** Format: double */
            energy_used_kwh?: number | null;
            /** Format: double */
            charger_efficiency?: number | null;
            /** Format: double */
            start_battery_level?: number | null;
            /** Format: double */
            end_battery_level?: number | null;
            /** Format: double */
            start_range_km?: number | null;
            /** Format: double */
            end_range_km?: number | null;
            /** Format: double */
            power_max_kw?: number | null;
            /** Format: double */
            outside_temp_avg?: number | null;
            /** Format: double */
            cost?: number | null;
            /** Format: double */
            cost_per_kwh?: number | null;
            /** @description Where `cost` came from: `teslamate` | `geofence` | `manual` | `dcfc` | `schedule`; null when no cost. */
            cost_source?: string | null;
            price_suggestion?: components["schemas"]["SuggestionBrief"] | null;
            tesla_bill?: components["schemas"]["BillBrief"] | null;
            network?: components["schemas"]["NetworkRef"] | null;
        };
        ChargeTotals: {
            /** Format: int64 */
            sessions: number;
            /** Format: double */
            energy_added_kwh: number;
            /** Format: double */
            energy_used_kwh: number;
            /** Format: double */
            cost?: number | null;
            /** Format: double */
            avg_cost_per_kwh?: number | null;
            /** Format: double */
            charger_efficiency?: number | null;
            /** Format: double */
            duration_min: number;
            /** Format: double */
            ac_kwh: number;
            /** Format: double */
            dc_kwh: number;
            /** Format: double */
            free_kwh: number;
        };
        ChargeWindow: {
            start: components["schemas"]["Iso"];
            end: components["schemas"]["Iso"];
            /** Format: double */
            price_per_kwh: number;
            kind: components["schemas"]["RateKind"];
            /** Format: double */
            energy_kwh: number;
            /** Format: double */
            cost: number;
            /** Format: double */
            soc_from: number;
            /** Format: double */
            soc_to: number;
        };
        ChargingCurveCheck: {
            /** Format: double */
            rated_peak_kw?: number | null;
            /** Format: double */
            threshold_pct: number;
            /** Format: double */
            min_start_soc: number;
            /** Format: int32 */
            sessions: number;
            /** Format: double */
            median_peak_kw?: number | null;
            /** Format: double */
            median_ratio_pct?: number | null;
            slow: components["schemas"]["SlowSession"][];
            /** Format: int32 */
            slow_count: number;
        };
        /** @description `ChargingNetworks` in docs/API.md. */
        ChargingNetworks: {
            totals: components["schemas"]["NetworkTotals"];
            /** @description Most cost first (null = 0), then energy, then name. */
            networks: components["schemas"]["NetworkStats"][];
            /** @description Chronological; only buckets with sessions. */
            buckets: components["schemas"]["NetworkBucket"][];
        };
        ChatInput: {
            conversation_id?: string | null;
            message: string;
            /** Format: int64 */
            car_id?: number | null;
            timezone?: string | null;
        };
        /** @enum {string} */
        Chemistry: "lfp" | "nca" | "nmc" | "unknown";
        /** @enum {string} */
        ClassId: "midsize_sedan_v6" | "large_luxury_sedan_v8" | "midsize_suv_v6" | "large_suv_v8" | "fullsize_pickup_v8";
        /** @description `POST /api/v1/drivers/{id}/clock-in` body. */
        ClockInInput: {
            /** Format: int64 */
            car_id: number;
            /**
             * Format: date-time
             * @description Default now; not in the future (2 minutes of slack).
             */
            at?: string | null;
            note?: string | null;
        };
        /** @description `POST /api/v1/drivers/{id}/clock-out` body (may be empty). */
        ClockOutInput: {
            /**
             * Format: date-time
             * @description Default now; must be after the clock-in time.
             */
            at?: string | null;
        };
        /** @description Mirrors `control::CommandLogEntry` (compiled only with `car-control`). */
        CommandLogEntry: {
            /** Format: int64 */
            id: number;
            at: components["schemas"]["Iso"];
            /** Format: int64 */
            car_id: number;
            user?: string | null;
            /** @description `ui` or `agent`. */
            via: string;
            command: components["schemas"]["CarCommandName"];
            params: {
                [key: string]: components["schemas"]["CommandParam"];
            };
            /** @description `pending` | `ok` | `failed` (car refused) | `error` (not delivered). */
            result: string;
            detail?: string | null;
            /** Format: int32 */
            duration_ms?: number | null;
        };
        /** @description One command parameter: a number or a boolean. */
        CommandParam: number | boolean;
        /** @description Mirrors `control::CommandResult` (compiled only with `car-control`). */
        CommandResult: {
            /**
             * Format: int64
             * @description Audit log id.
             */
            id: number;
            /** Format: int64 */
            car_id: number;
            command: components["schemas"]["CarCommandName"];
            ok: boolean;
            reason?: string | null;
            at: components["schemas"]["Iso"];
        };
        /** @description `ComparisonVehicle` in docs/API.md. */
        ComparisonVehicle: {
            mode: components["schemas"]["VehicleMode"];
            class_id?: components["schemas"]["ClassId"] | null;
            label: string;
            /** Format: double */
            mpg: number;
            /** Format: double */
            l_per_100km: number;
            grade: components["schemas"]["FuelGrade"];
            car_model?: string | null;
        };
        /** @enum {string} */
        Confidence: "exact" | "approx";
        /** @description `ConnectedVehicle` in docs/API.md (never a VIN). */
        ConnectedVehicle: {
            name?: string | null;
            model?: string | null;
            /** Format: int32 */
            model_year?: number | null;
        };
        /** @description `Connectivity` in docs/API.md. */
        Connectivity: {
            providers: components["schemas"]["ConnectivityProvider"][];
        };
        /** @description `ConnectivityCounts` in docs/API.md: rows mirrored for one source. */
        ConnectivityCounts: {
            /** Format: int64 */
            vehicles: number;
            /** Format: int64 */
            drives: number;
            /** Format: int64 */
            charges: number;
            /** Format: int64 */
            positions: number;
        };
        /** @description `ConnectivityProvider` in docs/API.md. */
        ConnectivityProvider: {
            id: components["schemas"]["ProviderId"];
            /** @description Display name of the logger, e.g. `RivianMate`. */
            name: string;
            /** @description The vehicle make it logs, e.g. `Rivian`. */
            make: string;
            status: components["schemas"]["ProviderStatus"];
            /** @description `host:port/database` (never the user or password); `null` when not configured. */
            host?: string | null;
            /** @description `env` or `file` (`<VAR>_FILE`); `null` when not configured. */
            config_source?: string | null;
            /** @description `direct` (Aperture reads the logger's own tables) or `mirror` (copied into AVD tables). */
            mode: string;
            vehicles: components["schemas"]["ConnectedVehicle"][];
            counts?: components["schemas"]["ConnectivityCounts"] | null;
            last_sync_at?: components["schemas"]["Iso"] | null;
            last_success_at?: components["schemas"]["Iso"] | null;
            last_error?: string | null;
            /** @description Columns the logger's database lacks (schema mismatch); empty when fine. */
            schema_missing: string[];
            syncing: boolean;
            /** @description Environment variable that configures it; `null` for planned providers. */
            setup_env?: string | null;
        };
        /** @description `CostSegment` in docs/API.md. */
        CostSegment: {
            start: components["schemas"]["Iso"];
            end: components["schemas"]["Iso"];
            rate: components["schemas"]["Rate"];
            /** @description Rule name; `None` = the default rate. */
            rule?: string | null;
            /** Format: double */
            energy_kwh: number;
            /** Format: double */
            minutes: number;
            /** Format: double */
            cost: number;
        };
        Counts: {
            /** Format: int64 */
            total: number;
            /** Format: int64 */
            applied: number;
            /** Format: int64 */
            matched: number;
            /** Format: int64 */
            unmatched: number;
            /** Format: int64 */
            needs_fx: number;
            /** Format: int64 */
            skipped_manual: number;
        };
        /**
         * @description `DataSource` in docs/API.md.
         * @enum {string}
         */
        DataSource: "teslamate" | "teslamateapi";
        DayRate: {
            /** Format: date */
            date: string;
            /** Format: double */
            rate: number;
        };
        DcfcKeyView: {
            configured: boolean;
            source?: components["schemas"]["KeySource"] | null;
            last4?: string | null;
            /** @description Whether a key entered in Settings can be saved (state dir writable). */
            writable: boolean;
            state_dir: string;
        };
        DcfcSettings: {
            enabled: boolean;
            mode: components["schemas"]["Mode"];
            effective_mode: components["schemas"]["Mode"];
            use_member_rate: boolean;
            currency: string;
            auto_available: boolean;
            fx_enabled: boolean;
            key: components["schemas"]["DcfcKeyView"];
        };
        DcfcSettingsInput: {
            enabled?: boolean | null;
            mode?: components["schemas"]["Mode"] | null;
            use_member_rate?: boolean | null;
            /** @description Write-only. Saved to `secrets.age`, never returned. */
            api_key?: string | null;
            clear_key?: boolean | null;
        };
        /** @description `DcfcStatus` in docs/API.md. */
        DcfcStatus: {
            enabled: boolean;
            configured: boolean;
            running: boolean;
            /** Format: date-time */
            last_sync?: string | null;
            last_result?: components["schemas"]["RunResult"] | null;
            last_error?: string | null;
            /** Format: int64 */
            pending: number;
            quota?: components["schemas"]["Quota"] | null;
        };
        DcfcTestResult: {
            ok: boolean;
            plan: string;
            /** Format: int64 */
            limit: number;
            /** Format: int64 */
            used: number;
            /** Format: int64 */
            remaining: number;
            /** Format: date-time */
            resets_at?: string | null;
        };
        DeparturePlan: {
            /** Format: int64 */
            car_id: number;
            enabled: boolean;
            time: string;
            days: number[];
            timezone: string;
            /** Format: int32 */
            target_soc?: number | null;
            /** @description "Precondition before departure" (sent to the car only via a confirmed command). */
            precondition?: boolean;
            /** @description "Start charging so it's ready" (off-peak charging finished by departure). */
            charge_ready?: boolean;
        };
        DeparturePlanInput: {
            enabled: boolean;
            time: string;
            days: number[];
            timezone: string;
            /** Format: int64 */
            target_soc?: number | null;
            precondition?: boolean;
            charge_ready?: boolean;
        };
        DrainRates: {
            /** Format: double */
            asleep_w?: number | null;
            /** Format: double */
            awake_w?: number | null;
        };
        DriveBucket: {
            start: components["schemas"]["Iso"];
            /** Format: int64 */
            drives: number;
            /** Format: double */
            distance_km: number;
            /** Format: double */
            duration_min: number;
            /** Format: double */
            energy_kwh: number;
            /** Format: double */
            efficiency_wh_km?: number | null;
        };
        DriveDetail: components["schemas"]["DriveSummary"] & {
            /** @description Path points (see `PathPoint` in docs/API.md) */
            path: (number | null)[][];
        };
        /** @description `DriveFsd` in docs/API.md. */
        DriveFsd: {
            /** Format: int64 */
            drive_id: number;
            available: boolean;
            /** Format: double */
            fsd_km?: number | null;
            /** Format: double */
            driven_km?: number | null;
            /** Format: double */
            pct?: number | null;
            denominator?: string | null;
            increments: number;
            segments: components["schemas"]["Segment"][];
        };
        DriveStats: {
            totals: components["schemas"]["DriveTotals"];
            buckets: components["schemas"]["DriveBucket"][];
            efficiency_by_temp: components["schemas"]["EffByTemp"][];
            efficiency_by_speed: components["schemas"]["EffBySpeed"][];
        };
        DriveSummary: {
            /** Format: int64 */
            id: number;
            /** Format: int64 */
            car_id: number;
            start_date: components["schemas"]["Iso"];
            end_date?: components["schemas"]["Iso"] | null;
            /** Format: double */
            duration_min?: number | null;
            start: components["schemas"]["Place"];
            end: components["schemas"]["Place"];
            /** Format: double */
            distance_km?: number | null;
            /** Format: double */
            speed_max?: number | null;
            /** Format: double */
            power_max?: number | null;
            /** Format: double */
            power_min?: number | null;
            /** Format: double */
            start_battery_level?: number | null;
            /** Format: double */
            end_battery_level?: number | null;
            /** Format: double */
            start_range_km?: number | null;
            /** Format: double */
            end_range_km?: number | null;
            /** Format: double */
            energy_kwh?: number | null;
            /** Format: double */
            efficiency_wh_km?: number | null;
            /** Format: double */
            outside_temp_avg?: number | null;
            /** Format: double */
            inside_temp_avg?: number | null;
            /** Format: double */
            ascent?: number | null;
            /** Format: double */
            descent?: number | null;
        };
        DriveTotals: {
            /** Format: int64 */
            drives: number;
            /** Format: double */
            distance_km: number;
            /** Format: double */
            duration_min: number;
            /** Format: double */
            energy_kwh: number;
            /** Format: double */
            efficiency_wh_km?: number | null;
            /** Format: double */
            speed_max?: number | null;
            /** Format: double */
            avg_speed_kmh?: number | null;
        };
        Driver: {
            /** Format: int64 */
            id: number;
            name: string;
            note?: string | null;
            /** @description Reserved: the SSO/proxy user name this driver will sign in as (future multi-user); not used for auth today. */
            login?: string | null;
            active: boolean;
            /** Format: date-time */
            created_at: string;
            /** Format: date-time */
            updated_at: string;
            current?: components["schemas"]["DriverAssignment"] | null;
        };
        DriverAssignment: {
            /** Format: int64 */
            id: number;
            /** Format: int64 */
            driver_id: number;
            /** Format: int64 */
            car_id: number;
            /** @description Which data provider records the car. */
            source: components["schemas"]["ProviderId"];
            /** Format: date-time */
            start: string;
            /**
             * Format: date-time
             * @description `null` = still clocked in.
             */
            end?: string | null;
            note?: string | null;
            /** @description The authenticated user who recorded it. */
            created_by: string;
            /** Format: date-time */
            created_at: string;
        };
        /** @description `POST` / `PUT /api/v1/drivers` body. */
        DriverInput: {
            /** @description 1..60 characters. */
            name: string;
            note?: string | null;
            /** @description Reserved: the SSO/proxy user name this driver will sign in as (future multi-user); not used for auth today. */
            login?: string | null;
            /** @description Default `true`. */
            active?: boolean | null;
        };
        EcbStatus: {
            enabled: boolean;
            needed: boolean;
            /** Format: date-time */
            last_sync?: string | null;
            last_error?: string | null;
            /** Format: date */
            history_from?: string | null;
            latest?: components["schemas"]["DayRate"] | null;
        };
        EffBySpeed: {
            /** Format: double */
            speed_kmh: number;
            /** Format: double */
            efficiency_wh_km: number;
            /** Format: double */
            distance_km: number;
        };
        EffByTemp: {
            /** Format: double */
            temp_c: number;
            /** Format: double */
            efficiency_wh_km: number;
            /** Format: double */
            distance_km: number;
        };
        EfficiencyCheck: {
            /** Format: double */
            rated_wh_km?: number | null;
            /** Format: double */
            real_wh_km?: number | null;
            /** Format: double */
            ratio_pct?: number | null;
            /** Format: double */
            distance_km: number;
        };
        /** @enum {string} */
        Effort: "low" | "medium" | "high";
        /**
         * @description `Health.egress` (mirrors `crate::egress::EgressStatus`, which is integrity-locked;
         *     `egress_status_schema_matches` keeps the two in step).
         */
        EgressStatus: {
            /** @description Public hosts Aperture may currently contact. */
            external: string[];
            /** @description Internal clients reach only private Docker-network addresses. */
            internal_allowed: boolean;
            /** @description Active internal purposes. */
            internal: string[];
            /** @description `APERTURE_EGRESS_ALLOW_TAILNET`. */
            tailnet: boolean;
            /** @description The selected AI provider (`anthropic` | `openai` | `gemini` | `local`), if any. */
            ai_provider?: string | null;
            /** @description The selected AI provider's host (`local` for the internal provider). */
            ai_host?: string | null;
            /** @description False while Ultra Secure Mode has internet access off. */
            internet_access: boolean;
            /** @description True when `APERTURE_ULTRA_SECURE` forces the mode. */
            ultra_secure_locked: boolean;
            /** @description Build fingerprint of the egress policy. */
            fingerprint: string;
        };
        /**
         * @description EIA `duoarea` facet values offered in Settings.
         * @enum {string}
         */
        EiaArea: "NUS" | "R10" | "R20" | "R30" | "R40" | "R50" | "SCA";
        EiaStatus: {
            enabled: boolean;
            area: components["schemas"]["EiaArea"];
            grade: components["schemas"]["FuelGrade"];
            key: components["schemas"]["FuelKeyView"];
            /** Format: date-time */
            last_sync?: string | null;
            last_error?: string | null;
            running: boolean;
            /** Format: int64 */
            weeks: number;
            /** Format: date */
            history_from?: string | null;
            latest?: components["schemas"]["WeekPrice"] | null;
        };
        /** @description `encryption` in `GET /api/v1/security` (`EncryptionStatus` in docs/API.md). */
        EncryptionStatus: {
            /** @description The master key is loaded: `secrets.age`, Ion history and raw Tesla JSON are encrypted. */
            at_rest: boolean;
            /**
             * @description The age identity at `APERTURE_MASTER_KEY_FILE`.
             * @example present
             */
            master_key: string;
            /**
             * @description Secrets file format (age X25519).
             * @example age
             */
            scheme: string;
            /** @description A legacy plaintext `secrets.env` is waiting for a master key. */
            plaintext_pending: boolean;
            /** @description Ion conversations are stored (encrypted). */
            ion_history: boolean;
            /** @description Raw Tesla charging-history JSON is stored (encrypted). */
            tesla_raw_json: boolean;
        };
        EnergyBand: {
            /** Format: double */
            p10: number;
            /** Format: double */
            p50: number;
            /** Format: double */
            p90: number;
        };
        EnergyBreakdown: {
            /** Format: int64 */
            car_id: number;
            from?: components["schemas"]["Iso"] | null;
            to?: components["schemas"]["Iso"] | null;
            /** Format: double */
            charged_kwh: number;
            /** Format: double */
            added_kwh: number;
            /** Format: double */
            charging_loss_kwh: number;
            /** Format: double */
            driving_kwh: number;
            /** Format: double */
            idle_kwh: number;
            /** Format: double */
            idle_awake_kwh: number;
            /** Format: double */
            idle_asleep_kwh: number;
            /** Format: double */
            other_kwh: number;
        };
        ErrorDetail: {
            /**
             * @description Machine-readable code, e.g. `invalid_request`, `unauthorized`, `csrf`, `view_only`,
             *     `not_found`, `rate_limited`.
             */
            code: string;
            /** @description Human-readable; never contains internals (SQL, stack traces, secrets). */
            message: string;
            auth_mode?: components["schemas"]["AuthMode"] | null;
        };
        EventToggles: {
            charge_complete: boolean;
            plugged_not_charging: boolean;
            unplugged_below: boolean;
            sentry_triggered: boolean;
            update_available: boolean;
            smart_charge_failed?: boolean;
        };
        EventTogglesPatch: {
            charge_complete?: boolean | null;
            plugged_not_charging?: boolean | null;
            unplugged_below?: boolean | null;
            sentry_triggered?: boolean | null;
            update_available?: boolean | null;
            smart_charge_failed?: boolean | null;
        };
        /** @description TeslaMate's flat geofence tariff, recorded while a schedule is enabled. */
        FlatTariff: {
            billing_type: string;
            /** Format: double */
            cost_per_unit?: number | null;
            /** Format: double */
            session_fee?: number | null;
        };
        FsdDrive: {
            /** Format: int64 */
            drive_id: number;
            start_date: components["schemas"]["Iso"];
            /** Format: double */
            distance_km?: number | null;
            /** Format: double */
            fsd_km: number;
            /** Format: double */
            pct?: number | null;
        };
        FsdMonth: {
            month: components["schemas"]["Iso"];
            /** Format: double */
            fsd_km: number;
            /** Format: double */
            driven_km: number;
            /** Format: double */
            pct?: number | null;
        };
        FsdStatus: {
            available: boolean;
            stream: string;
            last_sample_at?: components["schemas"]["Iso"] | null;
            /** Format: int64 */
            samples: number;
            history_synced_at?: components["schemas"]["Iso"] | null;
            last_error?: string | null;
        };
        /** @description `FsdSummary` in docs/API.md. */
        FsdSummary: {
            /** Format: int64 */
            car_id: number;
            from?: components["schemas"]["Iso"] | null;
            to?: components["schemas"]["Iso"] | null;
            available: boolean;
            first_sample?: components["schemas"]["Iso"] | null;
            last_sample?: components["schemas"]["Iso"] | null;
            /** Format: double */
            fsd_km: number;
            /** Format: double */
            driven_km: number;
            /** Format: double */
            pct?: number | null;
            months: components["schemas"]["FsdMonth"][];
            /** @description Drives in the window that start after the first sample (`drives` holds the newest 100). */
            covered_drives: number;
            drives: components["schemas"]["FsdDrive"][];
        };
        /** @enum {string} */
        FuelGrade: "regular" | "premium";
        FuelInput: {
            /** @description Write-only. Saved to `secrets.age`, never returned. */
            eia_api_key?: string | null;
            clear_eia_key?: boolean | null;
        };
        FuelKeyView: {
            configured: boolean;
            source?: components["schemas"]["KeySource"] | null;
            last4?: string | null;
            writable: boolean;
            state_dir: string;
        };
        /** @description `FuelStatus` in docs/API.md. */
        FuelStatus: {
            vehicle?: components["schemas"]["ComparisonVehicle"] | null;
            classes: components["schemas"]["VehicleClass"][];
            areas: components["schemas"]["AreaInfo"][];
            units: string;
            currency: string;
            eia: components["schemas"]["EiaStatus"];
            ecb: components["schemas"]["EcbStatus"];
            price: components["schemas"]["TodayPrice"];
        };
        FuelUsed: {
            vehicle: components["schemas"]["ComparisonVehicle"];
            price_source: components["schemas"]["PriceSource"];
            grade: components["schemas"]["FuelGrade"];
            area?: components["schemas"]["EiaArea"] | null;
            /** Format: double */
            avg_price_per_l?: number | null;
            /** Format: double */
            eia_km: number;
            /** Format: double */
            fallback_km: number;
            fx?: components["schemas"]["FxUsed"] | null;
        };
        /** @description `FxConverted` in docs/API.md. */
        FxConverted: {
            currency: string;
            /** Format: double */
            cost: number;
            /**
             * Format: double
             * @description 1 USD in `currency`.
             */
            rate: number;
            /** Format: date */
            date: string;
            source: string;
        };
        FxUsed: {
            source: string;
            currency: string;
            /** Format: date */
            date: string;
        };
        GarageCarSummary: {
            /** Format: int64 */
            car_id: number;
            /** Format: double */
            odometer_km?: number | null;
            lifetime: components["schemas"]["Lifetime"];
            last_30d: components["schemas"]["Last30d"];
        };
        GarageChargeCar: {
            /** Format: int64 */
            car_id: number;
            /** Format: int64 */
            sessions: number;
            /** Format: double */
            energy_added_kwh: number;
            /** Format: double */
            cost?: number | null;
            /** Format: double */
            avg_cost_per_kwh?: number | null;
        };
        GarageChargeStats: components["schemas"]["ChargeStats"] & {
            car_ids: number[];
            by_car: components["schemas"]["GarageChargeCar"][];
        };
        GarageDriveCar: {
            /** Format: int64 */
            car_id: number;
            /** Format: int64 */
            drives: number;
            /** Format: double */
            distance_km: number;
            /** Format: double */
            duration_min: number;
            /** Format: double */
            energy_kwh: number;
            /** Format: double */
            efficiency_wh_km?: number | null;
        };
        GarageDriveStats: components["schemas"]["DriveStats"] & {
            car_ids: number[];
            by_car: components["schemas"]["GarageDriveCar"][];
        };
        GarageSummary: {
            /** @description The cars included, in `Car[]` order. */
            car_ids: number[];
            /** @description Sums over the cars; efficiency is distance-weighted; cost is null only when every car's is. */
            lifetime: components["schemas"]["Lifetime"];
            last_30d: components["schemas"]["Last30d"];
            /** @description One per included car, same order as `car_ids`. */
            cars: components["schemas"]["GarageCarSummary"][];
        };
        Geofence: {
            /** Format: int64 */
            id: number;
            name: string;
            /** Format: double */
            latitude: number;
            /** Format: double */
            longitude: number;
            /** Format: double */
            radius: number;
            billing_type: components["schemas"]["BillingType"];
            /** Format: double */
            cost_per_unit?: number | null;
            /** Format: double */
            session_fee?: number | null;
            inserted_at: components["schemas"]["Iso"];
            updated_at: components["schemas"]["Iso"];
            stats: components["schemas"]["GeofenceStats"];
            tariff?: components["schemas"]["GeofenceTariff"] | null;
            /** @description Whose geofence this is (docs/API.md `GeofenceOrigin`); set by `crate::geofence_backend`. */
            origin: components["schemas"]["GeofenceOrigin"];
        };
        GeofenceImpact: {
            /** Format: int64 */
            charges_matched: number;
            /** Format: int64 */
            drives_start_matched: number;
            /** Format: int64 */
            drives_end_matched: number;
            overlaps: components["schemas"]["Overlap"][];
            /** Format: int64 */
            charges_cost_recalculable: number;
        };
        GeofenceInput: {
            name: string;
            /** Format: double */
            latitude: number;
            /** Format: double */
            longitude: number;
            /** Format: double */
            radius: number;
            billing_type: components["schemas"]["BillingType"];
            /** Format: double */
            cost_per_unit?: number | null;
            /** Format: double */
            session_fee?: number | null;
            /**
             * Format: int64
             * @description Only used by the impact preview.
             */
            id?: number | null;
        };
        /**
         * @description `GeofenceOrigin` in docs/API.md.
         * @enum {string}
         */
        GeofenceOrigin: "teslamate" | "aperture";
        GeofenceRef: {
            /** Format: int64 */
            id: number;
            name: string;
        };
        GeofenceStats: {
            /** Format: int64 */
            charges: number;
            /** Format: int64 */
            drives_start: number;
            /** Format: int64 */
            drives_end: number;
        };
        /**
         * @description `GeofenceSync` in docs/API.md.
         * @enum {string}
         */
        GeofenceSync: "aperture_only" | "synced" | "synced_read_only";
        /** @description `GeofenceTariff` in docs/API.md. */
        GeofenceTariff: {
            /** Format: int64 */
            geofence_id: number;
            enabled: boolean;
            schedule: components["schemas"]["RateSchedule"];
            updated_at: components["schemas"]["Iso"];
            enabled_at?: components["schemas"]["Iso"] | null;
            saved_flat?: components["schemas"]["FlatTariff"] | null;
        };
        GeofenceTariffInput: {
            enabled: boolean;
            schedule: components["schemas"]["RateSchedule"];
        };
        /** @enum {string} */
        GradeChoice: "auto" | "regular" | "premium";
        Health: {
            status: string;
            db: boolean;
            mqtt: boolean;
            teslamate_schema_version?: string | null;
            teslamate_schema: components["schemas"]["SchemaStatus"];
            /** @description Where TeslaMate data comes from (docs/API.md "Data source: TeslaMateApi mirror"). */
            source: components["schemas"]["DataSource"];
            version: string;
            egress: components["schemas"]["EgressStatus"];
            car_control: string;
            car_control_reason?: string | null;
        };
        HeatCell: {
            h3: string;
            /** Format: double */
            kwh: number;
            /** Format: double */
            regen_kwh: number;
            /** Format: double */
            km: number;
            /** Format: double */
            wh_per_km?: number | null;
            /** Format: int64 */
            samples: number;
        };
        Heatmap: {
            /** Format: int32 */
            resolution: number;
            metric: string;
            cells: components["schemas"]["HeatCell"][];
            /** Format: double */
            max_kwh: number;
            /** Format: double */
            max_wh_per_km?: number | null;
            /** Format: int64 */
            drives: number;
            bounds?: number[] | null;
        };
        IdlePeriod: {
            start: components["schemas"]["Iso"];
            end: components["schemas"]["Iso"];
            /** Format: double */
            hours: number;
            /** Format: double */
            start_soc?: number | null;
            /** Format: double */
            end_soc?: number | null;
            /** Format: double */
            soc_lost?: number | null;
            /** Format: double */
            start_range_km?: number | null;
            /** Format: double */
            end_range_km?: number | null;
            /** Format: double */
            range_lost_km?: number | null;
            /** Format: double */
            energy_kwh?: number | null;
            /** Format: double */
            asleep_pct?: number | null;
            /** Format: double */
            per_day_km?: number | null;
            /** Format: double */
            per_day_pct?: number | null;
            /** Format: double */
            per_day_kwh?: number | null;
        };
        InsightSettings: {
            /**
             * Format: double
             * @description Consecutive drives closer than this form one trip.
             */
            trip_gap_hours: number;
            /**
             * Format: double
             * @description A trip needs more than this distance, or a DC charge.
             */
            trip_min_km: number;
            /**
             * Format: double
             * @description Grid carbon intensity at the wall.
             */
            grid_co2_g_per_kwh: number;
            vehicle_mode: components["schemas"]["VehicleMode"];
            vehicle_class?: components["schemas"]["ClassId"] | null;
            /**
             * Format: double
             * @description Custom comparison consumption (`vehicle_mode = custom`).
             */
            petrol_l_per_100km: number;
            fuel_grade: components["schemas"]["GradeChoice"];
            fuel_price_source: components["schemas"]["PriceSource"];
            /**
             * Format: double
             * @description "My price" in the app currency per litre.
             */
            petrol_price_per_l: number;
            /** @description Opt-in egress to api.eia.gov. */
            eia_enabled: boolean;
            eia_area: components["schemas"]["EiaArea"];
            /** @description Opt-in egress to www.ecb.europa.eu. */
            ecb_enabled: boolean;
        };
        InsightSettingsPatch: {
            /** Format: double */
            trip_gap_hours?: number | null;
            /** Format: double */
            trip_min_km?: number | null;
            /** Format: double */
            grid_co2_g_per_kwh?: number | null;
            vehicle_mode?: components["schemas"]["VehicleMode"] | null;
            vehicle_class?: components["schemas"]["ClassId"] | null;
            /** Format: double */
            petrol_l_per_100km?: number | null;
            fuel_grade?: components["schemas"]["GradeChoice"] | null;
            fuel_price_source?: components["schemas"]["PriceSource"] | null;
            /** Format: double */
            petrol_price_per_l?: number | null;
            eia_enabled?: boolean | null;
            eia_area?: components["schemas"]["EiaArea"] | null;
            ecb_enabled?: boolean | null;
        };
        /**
         * Format: date-time
         * @description ISO-8601 UTC timestamp, e.g. 2026-11-30T14:00:00Z
         */
        Iso: string;
        Items_ParkingSpot: {
            items: {
                key: string;
                label: string;
                /** Format: int64 */
                geofence_id?: number | null;
                /** Format: double */
                latitude: number;
                /** Format: double */
                longitude: number;
                /** Format: int32 */
                stays: number;
                /** Format: double */
                total_hours: number;
                /** Format: double */
                avg_hours: number;
                last_parked: components["schemas"]["Iso"];
                /** Format: double */
                soc_lost_per_day?: number | null;
            }[];
        };
        Items_ParkingStay: {
            items: {
                start: components["schemas"]["Iso"];
                end?: components["schemas"]["Iso"] | null;
                /** Format: double */
                hours: number;
                /** Format: int64 */
                drive_id: number;
                /** Format: int64 */
                next_drive_id?: number | null;
                place: components["schemas"]["Place"];
                /** Format: double */
                latitude: number;
                /** Format: double */
                longitude: number;
                /** Format: double */
                start_soc?: number | null;
                /** Format: double */
                end_soc?: number | null;
                /** Format: double */
                soc_lost?: number | null;
                charged: boolean;
                /** Format: double */
                charged_kwh?: number | null;
                /** Format: double */
                outside_temp?: number | null;
                /** Format: double */
                awake_pct?: number | null;
                sentry_likely?: boolean | null;
            }[];
        };
        /** @enum {string} */
        KeySource: "env" | "file" | "settings";
        Last30d: {
            /** Format: double */
            distance_km: number;
            /** Format: int64 */
            drives: number;
            /** Format: double */
            energy_added_kwh: number;
            /** Format: double */
            cost?: number | null;
            /** Format: double */
            efficiency_wh_km?: number | null;
        };
        LastCommand: {
            command: string;
            at: components["schemas"]["Iso"];
            ok: boolean;
            detail?: string | null;
        };
        Lifetime: {
            /** Format: double */
            distance_km: number;
            /** Format: int64 */
            drives: number;
            /** Format: double */
            energy_used_kwh: number;
            /** Format: int64 */
            charges: number;
            /** Format: double */
            energy_added_kwh: number;
            /** Format: double */
            cost?: number | null;
            /** Format: double */
            efficiency_wh_km?: number | null;
        };
        LiveEvent: {
            type: string;
            /** Format: int64 */
            car_id: number;
            state: components["schemas"]["LiveState"];
        };
        LiveState: {
            /** Format: int64 */
            car_id: number;
            updated_at?: components["schemas"]["Iso"] | null;
            display_name?: string | null;
            state?: string | null;
            since?: components["schemas"]["Iso"] | null;
            healthy?: boolean | null;
            version?: string | null;
            update_available?: boolean | null;
            update_version?: string | null;
            /** Format: double */
            latitude?: number | null;
            /** Format: double */
            longitude?: number | null;
            /** Format: double */
            heading?: number | null;
            /** Format: double */
            elevation?: number | null;
            geofence?: string | null;
            shift_state?: string | null;
            /** Format: double */
            speed?: number | null;
            /** Format: double */
            power?: number | null;
            /** Format: double */
            odometer?: number | null;
            /** Format: double */
            battery_level?: number | null;
            /** Format: double */
            usable_battery_level?: number | null;
            /** Format: double */
            est_battery_range_km?: number | null;
            /** Format: double */
            rated_battery_range_km?: number | null;
            /** Format: double */
            ideal_battery_range_km?: number | null;
            plugged_in?: boolean | null;
            charge_port_door_open?: boolean | null;
            /** Format: double */
            charge_energy_added?: number | null;
            /** Format: double */
            charge_limit_soc?: number | null;
            /** Format: double */
            charger_power?: number | null;
            /** Format: double */
            charger_voltage?: number | null;
            /** Format: double */
            charger_actual_current?: number | null;
            /** Format: double */
            charger_phases?: number | null;
            /** Format: double */
            charge_current_request?: number | null;
            /** Format: double */
            charge_current_request_max?: number | null;
            /** Format: double */
            time_to_full_charge?: number | null;
            scheduled_charging_start_time?: components["schemas"]["Iso"] | null;
            locked?: boolean | null;
            sentry_mode?: boolean | null;
            windows_open?: boolean | null;
            doors_open?: boolean | null;
            trunk_open?: boolean | null;
            frunk_open?: boolean | null;
            is_user_present?: boolean | null;
            is_climate_on?: boolean | null;
            is_preconditioning?: boolean | null;
            /** Format: double */
            inside_temp?: number | null;
            /** Format: double */
            outside_temp?: number | null;
            /** Format: double */
            tpms_pressure_fl?: number | null;
            /** Format: double */
            tpms_pressure_fr?: number | null;
            /** Format: double */
            tpms_pressure_rl?: number | null;
            /** Format: double */
            tpms_pressure_rr?: number | null;
            active_route_destination?: string | null;
            /** Format: double */
            active_route_minutes_to_arrival?: number | null;
            /** Format: double */
            active_route_miles_to_arrival?: number | null;
            /** Format: double */
            active_route_km_to_arrival?: number | null;
            /** Format: double */
            active_route_energy_at_arrival?: number | null;
            /** Format: double */
            active_route_traffic_minutes_delay?: number | null;
            /** Format: double */
            center_display_state?: number | null;
        };
        /** @description `POST /api/v1/auth/login` body. */
        LoginBody: {
            /** Format: password */
            password: string;
        };
        MapConfig: {
            pmtiles_url?: string | null;
            attribution?: string | null;
        };
        McpClient: {
            id: string;
            name: string;
            token_prefix: string;
            created_at: components["schemas"]["Iso"];
            last_used_at?: components["schemas"]["Iso"] | null;
            revoked_at?: components["schemas"]["Iso"] | null;
        };
        McpClientCreated: {
            client: components["schemas"]["McpClient"];
            /** @description Shown once; only the argon2 hash is stored. */
            token: string;
        };
        McpClientInput: {
            /** @description 1..60 characters. */
            name: string;
        };
        Me: {
            user?: string | null;
            auth_mode: components["schemas"]["AuthMode"];
            /**
             * @description Where to send the browser to end the SSO session (e.g. Cloudflare's
             *     `/cdn-cgi/access/logout`); `null` when there is none.
             */
            logout_url?: string | null;
        };
        /** @description `AiMessage` in docs/API.md: one bubble per user message and one per answer. */
        MessageView: {
            id: string;
            role: string;
            text: string;
            tools: components["schemas"]["ToolActivity"][];
            proposals: components["schemas"]["AiProposal"][];
            created_at: components["schemas"]["Iso"];
            stop_reason?: string | null;
        };
        /** @enum {string} */
        MirrorAuth: "basic" | "bearer";
        /** @description `MirrorConfigInput` in docs/API.md. */
        MirrorConfigInput: {
            /** @description `https://<instance>.api.myteslamate.com`, or `http(s)://` on the private network. */
            url: string;
            auth: components["schemas"]["MirrorAuth"];
            /** @description Basic: default = the instance name of a MyTeslaMate host. */
            user?: string | null;
            /**
             * Format: password
             * @description Password (basic) or API token (bearer). Write-only.
             */
            token: string;
            /** @description `PUT` only: switching to another instance empties the mirrored TeslaMate tables first. */
            reset?: boolean | null;
        };
        /**
         * @description Where the mirror config came from (`MirrorStatus.config_source`).
         * @enum {string}
         */
        MirrorConfigSource: "env" | "file" | "settings";
        /** @description `MirrorStatus.counts` in docs/API.md. */
        MirrorCounts: {
            /** Format: int64 */
            cars: number;
            /** Format: int64 */
            drives: number;
            /** Format: int64 */
            drives_with_path: number;
            /** Format: int64 */
            charges: number;
            /** Format: int64 */
            charges_with_curve: number;
            /** Format: int64 */
            updates: number;
        };
        /**
         * @description `MirrorProvider` in docs/API.md: MyTeslaMate's hosted add-on or a self-hosted TeslaMateApi.
         * @enum {string}
         */
        MirrorProvider: "myteslamate" | "teslamateapi";
        /** @description `MirrorStatus` in docs/API.md. */
        MirrorStatus: {
            source: components["schemas"]["DataSource"];
            /** @description TeslaMateApi host, never the token. */
            host?: string | null;
            auth?: components["schemas"]["MirrorAuth"] | null;
            token_last4?: string | null;
            /** @description Result of the last request; `null` before the first. */
            reachable?: boolean | null;
            /** @description E.g. Ultra Secure Mode blocks an external host. */
            blocked_reason?: string | null;
            syncing: boolean;
            last_sync_at?: components["schemas"]["Iso"] | null;
            last_success_at?: components["schemas"]["Iso"] | null;
            last_error?: string | null;
            live_polled_at?: components["schemas"]["Iso"] | null;
            counts: components["schemas"]["MirrorCounts"];
            /** @description Every finished drive/charge has its detail. */
            backfill_complete: boolean;
            config_source?: components["schemas"]["MirrorConfigSource"] | null;
            provider?: components["schemas"]["MirrorProvider"] | null;
            /** @description Basic-auth user name (not a secret); `null` for bearer. */
            user?: string | null;
            geofences?: components["schemas"]["GeofenceSync"] | null;
        };
        MirrorTestCar: {
            /** Format: int64 */
            id: number;
            name?: string | null;
        };
        /** @enum {string} */
        MirrorTestErrorCode: "blocked" | "unauthorized" | "addon_off" | "unreachable" | "upstream";
        /** @description `MirrorTestResult` in docs/API.md. */
        MirrorTestResult: {
            ok: boolean;
            provider: components["schemas"]["MirrorProvider"];
            cars: components["schemas"]["MirrorTestCar"][];
            units?: components["schemas"]["MirrorUnits"] | null;
            /** @description Safe, user-facing; never the token or a URL path. */
            error?: string | null;
            error_code?: components["schemas"]["MirrorTestErrorCode"] | null;
        };
        /** @description TeslaMate's display units (`/globalsettings`). */
        MirrorUnits: {
            /** @description `km` | `mi` */
            length: string;
            /** @description `C` | `F` */
            temperature: string;
        };
        /** @enum {string} */
        Mode: "suggest" | "auto";
        MonthUsage: {
            month: string;
            /** Format: double */
            spent_usd: number;
            /** Format: double */
            cap_usd: number;
            /** Format: double */
            remaining_usd: number;
            /** Format: int64 */
            requests: number;
            /** Format: int64 */
            input_tokens: number;
            /** Format: int64 */
            output_tokens: number;
            /** Format: int64 */
            cache_read_tokens: number;
            /** Format: int64 */
            cache_write_tokens: number;
            /**
             * Format: int64
             * @description Calls whose model has no known price (local / custom models): not counted in `spent_usd`.
             */
            unpriced_requests: number;
        };
        NetworkBucket: {
            start: components["schemas"]["Iso"];
            /** @description Only networks with sessions, in the order of `ChargingNetworks.networks`. */
            networks: components["schemas"]["NetworkBucketEntry"][];
        };
        NetworkBucketEntry: {
            key: string;
            /** Format: int64 */
            sessions: number;
            /** Format: double */
            energy_added_kwh: number;
            /** Format: double */
            cost?: number | null;
        };
        /** @description `NetworkCurve` in docs/API.md. */
        NetworkCurve: {
            key: string;
            name: string;
            /** @description Bins with ≥ 1 session, ascending soc. */
            typical: components["schemas"]["TypicalPoint"][];
            /** @description Newest first, ≤ 40. */
            sessions: components["schemas"]["NetworkCurveSession"][];
            /** @description Chronological, per month (UTC). */
            trend: components["schemas"]["TrendPoint"][];
        };
        /** @description `NetworkCurveSession` in docs/API.md. */
        NetworkCurveSession: {
            /** Format: int64 */
            charge_id: number;
            start_date: components["schemas"]["Iso"];
            /** @description As `StationStats.name`. */
            station: string;
            /** Format: double */
            soc_start?: number | null;
            /** Format: double */
            soc_end?: number | null;
            /** Format: double */
            power_max_kw?: number | null;
            /** Format: double */
            energy_added_kwh?: number | null;
            /** Format: double */
            outside_temp_avg?: number | null;
            /** @description `[soc bin, kW]`, ascending soc. */
            points: number[][];
        };
        /**
         * @description `ac` | `dc`
         * @enum {string}
         */
        NetworkKind: "ac" | "dc";
        /** @description `NetworkRef` in docs/API.md. */
        NetworkRef: {
            /** @description A known key or a slug: `^[a-z0-9_]{1,40}$`. */
            key: string;
            name: string;
            source: components["schemas"]["NetworkSource"];
        };
        /**
         * @description Where a session's network came from.
         * @enum {string}
         */
        NetworkSource: "tesla_bill" | "teslamate" | "dcfc" | "name" | "kind";
        /** @description `NetworkStats` in docs/API.md. */
        NetworkStats: {
            key: string;
            name: string;
            /** @description The kind of most of its sessions; ties → dc. */
            kind: components["schemas"]["NetworkKind"];
            /** Format: int64 */
            sessions: number;
            /**
             * Format: int64
             * @description Sessions with a known cost.
             */
            priced_sessions: number;
            /**
             * Format: int64
             * @description Sessions with cost = 0.
             */
            free_sessions: number;
            /** Format: double */
            energy_added_kwh: number;
            /** Format: double */
            energy_used_kwh: number;
            /**
             * Format: double
             * @description Σ known costs.
             */
            cost?: number | null;
            /**
             * Format: double
             * @description Σ cost / Σ added over priced sessions.
             */
            cost_per_kwh?: number | null;
            /**
             * Format: double
             * @description Σ cost / priced_sessions.
             */
            cost_per_session?: number | null;
            /** Format: double */
            duration_min: number;
            /** Format: double */
            avg_duration_min?: number | null;
            /** Format: double */
            avg_energy_kwh?: number | null;
            /**
             * Format: double
             * @description Σ added / Σ hours (sessions with duration > 0).
             */
            avg_power_kw?: number | null;
            /** Format: double */
            power_max_kw?: number | null;
            /** Format: double */
            avg_soc_start?: number | null;
            /** Format: double */
            avg_soc_end?: number | null;
            /**
             * Format: double
             * @description 0..1 of the window's Σ cost.
             */
            share_cost?: number | null;
            /**
             * Format: double
             * @description 0..1 of the window's Σ added.
             */
            share_energy: number;
            first_date: components["schemas"]["Iso"];
            last_date: components["schemas"]["Iso"];
            /** @description ≤ 20, most sessions first, then energy. */
            stations: components["schemas"]["StationStats"][];
        };
        NetworkTotals: {
            /** Format: int64 */
            sessions: number;
            /** Format: double */
            energy_added_kwh: number;
            /** Format: double */
            cost?: number | null;
            /** Format: double */
            duration_min: number;
            /** Format: int64 */
            networks: number;
        };
        NhtsaCheck: {
            field: string;
            offline?: string | null;
            nhtsa?: string | null;
            agree?: boolean | null;
        };
        NhtsaDecode: components["schemas"]["VpicData"] & {
            fetched_at: components["schemas"]["Iso"];
            cross_check: components["schemas"]["NhtsaCheck"][];
            filled: string[];
        };
        NotificationSettings: {
            enabled: boolean;
            provider: components["schemas"]["Provider"];
            events: components["schemas"]["EventToggles"];
            /** Format: double */
            unplugged_below_pct: number;
            target: components["schemas"]["NotificationTargetView"];
            token: components["schemas"]["NotificationTokenView"];
            last_sent?: components["schemas"]["Iso"] | null;
            last_error?: string | null;
        };
        NotificationSettingsInput: {
            enabled?: boolean | null;
            provider?: components["schemas"]["Provider"] | null;
            events?: components["schemas"]["EventTogglesPatch"] | null;
            /** Format: double */
            unplugged_below_pct?: number | null;
            /** @description Write-only. Saved to `secrets.age`, never returned. */
            url?: string | null;
            clear_url?: boolean | null;
            /** @description Write-only. Saved to `secrets.age`, never returned. */
            token?: string | null;
            clear_token?: boolean | null;
        };
        NotificationTargetView: {
            configured: boolean;
            source?: components["schemas"]["KeySource"] | null;
            host?: string | null;
            writable: boolean;
            state_dir: string;
        };
        NotificationTestResult: {
            ok: boolean;
            /** Format: int32 */
            status: number;
        };
        NotificationTokenView: {
            configured: boolean;
            source?: components["schemas"]["KeySource"] | null;
            last4?: string | null;
        };
        Origin: {
            /** Format: double */
            latitude: number;
            /** Format: double */
            longitude: number;
            label?: string | null;
            source: string;
        };
        Overlap: {
            /** Format: int64 */
            id: number;
            name: string;
        };
        Page_ChargeSummary: {
            items: {
                /** Format: int64 */
                id: number;
                /** Format: int64 */
                car_id: number;
                start_date: components["schemas"]["Iso"];
                end_date?: components["schemas"]["Iso"] | null;
                /** Format: double */
                duration_min?: number | null;
                place: components["schemas"]["Place"];
                kind?: string | null;
                fast_charger_brand?: string | null;
                /** Format: double */
                energy_added_kwh?: number | null;
                /** Format: double */
                energy_used_kwh?: number | null;
                /** Format: double */
                charger_efficiency?: number | null;
                /** Format: double */
                start_battery_level?: number | null;
                /** Format: double */
                end_battery_level?: number | null;
                /** Format: double */
                start_range_km?: number | null;
                /** Format: double */
                end_range_km?: number | null;
                /** Format: double */
                power_max_kw?: number | null;
                /** Format: double */
                outside_temp_avg?: number | null;
                /** Format: double */
                cost?: number | null;
                /** Format: double */
                cost_per_kwh?: number | null;
                /** @description Where `cost` came from: `teslamate` | `geofence` | `manual` | `dcfc` | `schedule`; null when no cost. */
                cost_source?: string | null;
                price_suggestion?: components["schemas"]["SuggestionBrief"] | null;
                tesla_bill?: components["schemas"]["BillBrief"] | null;
                network?: components["schemas"]["NetworkRef"] | null;
            }[];
            next_cursor?: string | null;
        };
        Page_DriveSummary: {
            items: {
                /** Format: int64 */
                id: number;
                /** Format: int64 */
                car_id: number;
                start_date: components["schemas"]["Iso"];
                end_date?: components["schemas"]["Iso"] | null;
                /** Format: double */
                duration_min?: number | null;
                start: components["schemas"]["Place"];
                end: components["schemas"]["Place"];
                /** Format: double */
                distance_km?: number | null;
                /** Format: double */
                speed_max?: number | null;
                /** Format: double */
                power_max?: number | null;
                /** Format: double */
                power_min?: number | null;
                /** Format: double */
                start_battery_level?: number | null;
                /** Format: double */
                end_battery_level?: number | null;
                /** Format: double */
                start_range_km?: number | null;
                /** Format: double */
                end_range_km?: number | null;
                /** Format: double */
                energy_kwh?: number | null;
                /** Format: double */
                efficiency_wh_km?: number | null;
                /** Format: double */
                outside_temp_avg?: number | null;
                /** Format: double */
                inside_temp_avg?: number | null;
                /** Format: double */
                ascent?: number | null;
                /** Format: double */
                descent?: number | null;
            }[];
            next_cursor?: string | null;
        };
        ParkingCell: {
            h3: string;
            /** Format: double */
            hours: number;
            /** Format: int32 */
            stays: number;
        };
        ParkingHeatmap: {
            /** Format: int32 */
            resolution: number;
            cells: components["schemas"]["ParkingCell"][];
            /** Format: double */
            max_hours: number;
            /** Format: double */
            total_hours: number;
            /** Format: int32 */
            stays: number;
            /** Format: int32 */
            hidden_stays: number;
            bounds?: number[] | null;
        };
        ParkingSettings: {
            /** @description Stays inside these geofences are left out of the heat map and top spots. */
            hidden_geofence_ids: number[];
            /**
             * Format: double
             * @description Shorter stops are not stays.
             */
            min_stay_minutes: number;
        };
        ParkingSettingsPatch: {
            hidden_geofence_ids?: number[] | null;
            /** Format: double */
            min_stay_minutes?: number | null;
        };
        ParkingSpot: {
            key: string;
            label: string;
            /** Format: int64 */
            geofence_id?: number | null;
            /** Format: double */
            latitude: number;
            /** Format: double */
            longitude: number;
            /** Format: int32 */
            stays: number;
            /** Format: double */
            total_hours: number;
            /** Format: double */
            avg_hours: number;
            last_parked: components["schemas"]["Iso"];
            /** Format: double */
            soc_lost_per_day?: number | null;
        };
        ParkingStay: {
            start: components["schemas"]["Iso"];
            end?: components["schemas"]["Iso"] | null;
            /** Format: double */
            hours: number;
            /** Format: int64 */
            drive_id: number;
            /** Format: int64 */
            next_drive_id?: number | null;
            place: components["schemas"]["Place"];
            /** Format: double */
            latitude: number;
            /** Format: double */
            longitude: number;
            /** Format: double */
            start_soc?: number | null;
            /** Format: double */
            end_soc?: number | null;
            /** Format: double */
            soc_lost?: number | null;
            charged: boolean;
            /** Format: double */
            charged_kwh?: number | null;
            /** Format: double */
            outside_temp?: number | null;
            /** Format: double */
            awake_pct?: number | null;
            sentry_likely?: boolean | null;
        };
        PastCharger: {
            name: string;
            /** Format: int64 */
            geofence_id?: number | null;
            /** Format: double */
            latitude: number;
            /** Format: double */
            longitude: number;
            /** Format: int32 */
            sessions: number;
            last_used: components["schemas"]["Iso"];
            /** Format: double */
            max_power_kw?: number | null;
            /** Format: double */
            along_km: number;
            /** Format: double */
            off_route_km: number;
        };
        Place: {
            address?: string | null;
            /** Format: int64 */
            geofence_id?: number | null;
            geofence_name?: string | null;
            /** Format: double */
            latitude?: number | null;
            /** Format: double */
            longitude?: number | null;
        };
        PlaceHit: {
            kind: string;
            /** Format: int64 */
            id: number;
            label: string;
            /** Format: double */
            latitude: number;
            /** Format: double */
            longitude: number;
            /** Format: int64 */
            visits: number;
        };
        Point: {
            /** Format: double */
            latitude: number;
            /** Format: double */
            longitude: number;
            label?: string | null;
        };
        /** @enum {string} */
        PowerSource: "live" | "last_session" | "default";
        PreviewSegment: {
            start: components["schemas"]["Iso"];
            end: components["schemas"]["Iso"];
            rate: components["schemas"]["Rate"];
            rule?: string | null;
        };
        /** @enum {string} */
        PriceSource: "manual" | "eia";
        /** @description `PriceSuggestion` in docs/API.md. */
        PriceSuggestion: {
            /** Format: int64 */
            charge_id: number;
            station_id: string;
            station_name: string;
            network?: string | null;
            station_url?: string | null;
            /** Format: double */
            distance_m: number;
            unit: string;
            /** Format: double */
            rate: number;
            /** Format: double */
            session_fee?: number | null;
            /** Format: double */
            cost: number;
            currency: string;
            member_rate: boolean;
            price_basis: string;
            price_captured_at?: components["schemas"]["Iso"] | null;
            /** Format: double */
            applied_cost?: number | null;
            converted?: components["schemas"]["FxConverted"] | null;
            status: components["schemas"]["PriceSuggestionStatus"];
            created_at: components["schemas"]["Iso"];
            updated_at: components["schemas"]["Iso"];
        };
        /** @enum {string} */
        PriceSuggestionStatus: "pending" | "accepted" | "rejected" | "auto" | "undone";
        /** @enum {string} */
        Provider: "ntfy" | "webhook";
        /**
         * @description `ProviderId` in docs/API.md.
         * @enum {string}
         */
        ProviderId: "teslamate" | "rivianmate" | "lucidmate" | "bydmate" | "xiaomimate";
        /** @description `FleetProviderInfo` in docs/API.md. */
        ProviderInfo: {
            id: components["schemas"]["TeslaProviderId"];
            label: string;
            kind: string;
            host?: string | null;
            auth_host?: string | null;
            charging_history: boolean;
            fsd_miles: boolean;
            token_kind?: string | null;
            pricing_url?: string | null;
            token_url?: string | null;
        };
        /**
         * @description `ProviderStatus` in docs/API.md.
         * @enum {string}
         */
        ProviderStatus: "connected" | "pending" | "error" | "not_configured" | "planned";
        /** @description Daily quota as last reported by the API. */
        Quota: {
            /** Format: int64 */
            limit?: number | null;
            /** Format: int64 */
            remaining?: number | null;
            /** Format: date-time */
            reset_at?: string | null;
            plan?: string | null;
            /** Format: date-time */
            updated_at?: string | null;
        };
        RangeModelInfo: {
            /** Format: double */
            base_wh_km: number;
            /** Format: int64 */
            speed_band_kmh?: number | null;
            /** Format: int64 */
            temp_band_c?: number | null;
            base_source: components["schemas"]["BaseSource"];
            /** Format: double */
            climate_kw: number;
            /** Format: double */
            climate_kwh: number;
            /** Format: double */
            elevation_kwh: number;
            /** Format: double */
            regen_fraction: number;
            regen_source: string;
            /** Format: double */
            mass_kg: number;
            /** Format: double */
            capacity_kwh: number;
            capacity_source: string;
            spread: number[];
            samples: number;
        };
        RangePrediction: {
            /** Format: int64 */
            car_id: number;
            origin: components["schemas"]["Origin"];
            destination: components["schemas"]["Point"];
            route: components["schemas"]["RouteInfo"];
            round_trip: boolean;
            /** Format: double */
            start_soc: number;
            start_soc_source: string;
            /** Format: double */
            outside_temp_c?: number | null;
            temp_source?: string | null;
            /** Format: double */
            reserve_pct: number;
            model: components["schemas"]["RangeModelInfo"];
            energy_kwh: components["schemas"]["EnergyBand"];
            arrival: components["schemas"]["SocBand"];
            return?: components["schemas"]["SocBand"] | null;
            verdict: components["schemas"]["Verdict"];
            headline: string;
            /** Format: double */
            min_departure_soc: number;
            chargers: components["schemas"]["PastCharger"][];
            notes: string[];
        };
        Rate: {
            /** @description `free` | `per_kwh` | `per_minute` */
            type: string;
            /**
             * Format: double
             * @description Price in the app currency (required for `per_kwh` / `per_minute`), 0..=100000.
             */
            price?: number | null;
        };
        RateHours: {
            rate: components["schemas"]["Rate"];
            /** Format: double */
            hours: number;
        };
        /** @enum {string} */
        RateKind: "free" | "cheap" | "regular";
        /** @description One time-of-use window with its rate. */
        RateRule: {
            /** @description Shown in breakdowns ("Free weekend"), 1..60 chars. */
            name: string;
            /**
             * @description Half-open `[start, end)` on the weekly clock. `end` at or before `start`
             *     wraps (Fri 21:00 → Sun 21:00 = 48 h; Sun 23:00 → Mon 07:00 crosses the
             *     week). `end == start` covers the whole week. "Every night 23:00–07:00"
             *     is seven rules (Mon 23:00 → Tue 07:00, …, Sun 23:00 → Mon 07:00).
             */
            start: components["schemas"]["WeekTime"];
            end: components["schemas"]["WeekTime"];
            /** @description Local months 1..12 (of the instant being priced); `None` = all year. */
            months?: number[] | null;
            rate: components["schemas"]["Rate"];
            /**
             * Format: int32
             * @description The highest-priority matching rule wins; ties go to the earlier rule.
             */
            priority?: number;
        };
        /** @description A geofence's time-of-use tariff. */
        RateSchedule: {
            /** @description IANA zone the rules are written in, e.g. `America/Los_Angeles`. */
            timezone: string;
            /** @description Rate when no rule matches. */
            default: components["schemas"]["Rate"];
            rules?: components["schemas"]["RateRule"][];
            /**
             * Format: double
             * @description Fixed fee added once per session.
             */
            session_fee?: number | null;
        };
        RateSpan: {
            start: components["schemas"]["Iso"];
            end: components["schemas"]["Iso"];
            /** Format: double */
            price_per_kwh: number;
            kind: components["schemas"]["RateKind"];
        };
        RecalcInput: {
            /** @description `true`: only report what would change. */
            dry_run: boolean;
            /** @description Only sessions without a cost. */
            only_empty?: boolean;
            /** @description Also replace costs entered by hand. */
            overwrite_manual?: boolean;
        };
        RecalcResult: {
            dry_run: boolean;
            /** @description `flat` (TeslaMate's formula) or `schedule` (the enabled time-of-use schedule). */
            mode: string;
            /** Format: int64 */
            charges_updated: number;
            /**
             * Format: int64
             * @description Manual costs left alone because `overwrite_manual` was off.
             */
            skipped_manual: number;
            /** Format: double */
            total_cost_before?: number | null;
            /** Format: double */
            total_cost_after?: number | null;
            sample: components["schemas"]["RecalcSample"][];
        };
        RecalcSample: {
            /** Format: int64 */
            charge_id: number;
            start_date: components["schemas"]["Iso"];
            /** Format: double */
            before?: number | null;
            /** Format: double */
            after?: number | null;
            /** @description Per-segment breakdown (schedule mode only). */
            segments?: components["schemas"]["CostSegment"][] | null;
        };
        Recall: {
            campaign: string;
            report_date?: string | null;
            component?: string | null;
            summary?: string | null;
            consequence?: string | null;
            remedy?: string | null;
            park_it: boolean;
            park_outside: boolean;
            ota?: boolean | null;
        };
        RecallList: {
            enabled: boolean;
            make: string;
            model?: string | null;
            /** Format: int32 */
            model_year?: number | null;
            fetched_at?: components["schemas"]["Iso"] | null;
            items: components["schemas"]["Recall"][];
            error?: string | null;
        };
        Recap: {
            /** Format: int64 */
            car_id: number;
            period: string;
            label: string;
            from: components["schemas"]["Iso"];
            to: components["schemas"]["Iso"];
            /** Format: double */
            distance_km: number;
            /** Format: int32 */
            drives: number;
            /** Format: double */
            driving_min: number;
            /** Format: int32 */
            days_driven: number;
            /** Format: double */
            energy_kwh: number;
            /** Format: double */
            efficiency_wh_km?: number | null;
            /** Format: double */
            charged_kwh: number;
            /** Format: double */
            added_kwh: number;
            /** Format: int32 */
            charging_sessions: number;
            /** Format: double */
            ac_kwh: number;
            /** Format: double */
            dc_kwh: number;
            /** Format: double */
            cost?: number | null;
            /** Format: double */
            cost_per_100km?: number | null;
            /** Format: double */
            idle_kwh: number;
            savings: components["schemas"]["Savings"];
            top_places: components["schemas"]["TopPlace"][];
            longest_trip?: components["schemas"]["TripSummary"] | null;
            longest_drive?: components["schemas"]["DriveSummary"] | null;
            most_efficient_drive?: components["schemas"]["DriveSummary"] | null;
            buckets: components["schemas"]["RecapBucket"][];
        };
        RecapBucket: {
            start: components["schemas"]["Iso"];
            /** Format: double */
            distance_km: number;
            /** Format: double */
            energy_kwh: number;
            /** Format: double */
            cost?: number | null;
        };
        RouteInfo: {
            source: string;
            /** Format: double */
            distance_km: number;
            /** Format: double */
            straight_km: number;
            /** Format: double */
            detour_factor?: number | null;
            /** Format: int64 */
            drive_id?: number | null;
            matched_drives: number;
            reversed: boolean;
            /** Format: double */
            ascent_m?: number | null;
            /** Format: double */
            descent_m?: number | null;
            elevation_source?: string | null;
            /** Format: double */
            speed_kmh: number;
            /** Format: double */
            duration_min: number;
        };
        RunResult: {
            /** Format: int32 */
            processed: number;
            /** Format: int32 */
            suggested: number;
            /** Format: int32 */
            auto_applied: number;
            /** Format: int32 */
            unmatched: number;
            /** Format: int32 */
            errors: number;
        };
        Savings: {
            /** Format: int64 */
            car_id: number;
            from?: components["schemas"]["Iso"] | null;
            to?: components["schemas"]["Iso"] | null;
            /** Format: double */
            distance_km: number;
            /** Format: double */
            ev_kwh: number;
            /** Format: double */
            ev_cost?: number | null;
            /** Format: double */
            uncosted_kwh: number;
            ev_cost_complete: boolean;
            /** Format: double */
            petrol_litres: number;
            /** Format: double */
            petrol_cost: number;
            /** Format: double */
            saved?: number | null;
            /** Format: double */
            ev_co2_kg: number;
            /** Format: double */
            petrol_co2_kg: number;
            /** Format: double */
            co2_saved_kg: number;
            /** Format: double */
            petrol_co2_kg_per_l: number;
            fuel: components["schemas"]["FuelUsed"];
            settings: components["schemas"]["InsightSettings"];
        };
        /**
         * @description A part of the UI that depends on TeslaMate's schema.
         * @enum {string}
         */
        SchemaFeature: "core" | "dashboard" | "drives" | "charges" | "costs" | "geofences" | "map" | "insights";
        SchemaProblem: {
            kind: components["schemas"]["SchemaProblemKind"];
            /** @description `cars`, `positions.elevation`, `billing_type.per_minute`, `earthdistance`, `UPDATE drives`. */
            object: string;
            features: components["schemas"]["SchemaFeature"][];
        };
        /** @enum {string} */
        SchemaProblemKind: "table" | "column" | "enum_value" | "extension" | "privilege";
        SchemaReport: {
            status: components["schemas"]["SchemaStatus"];
            /**
             * Format: date-time
             * @description RFC 3339; null until the first check.
             */
            checked_at?: string | null;
            /** @description TeslaMate's latest migration (`schema_migrations`), e.g. `"20261102130000"`. */
            teslamate_schema_version?: string | null;
            problems: components["schemas"]["SchemaProblem"][];
            /** @description Union of `problems[].features`, sorted. */
            affected: components["schemas"]["SchemaFeature"][];
        };
        /** @enum {string} */
        SchemaStatus: "ok" | "mismatch" | "unchecked";
        SecurityEffective: {
            internet: boolean;
            vehicle_controls: boolean;
        };
        /** @description `PUT /api/v1/security` body. */
        SecurityPatch: {
            ultra_secure?: boolean | null;
            internet_access?: boolean | null;
            vehicle_controls?: boolean | null;
            /** @description Turning View-only mode off needs `confirm: true`. */
            view_only?: boolean | null;
            /** @description `true` to confirm loosening a switch (Ultra Secure Mode or View-only mode off). */
            confirm?: boolean | null;
        };
        /** @description `SecuritySettings` in docs/API.md. */
        SecuritySettings: {
            ultra_secure: boolean;
            internet_access: boolean;
            vehicle_controls: boolean;
            locked: boolean;
            effective: components["schemas"]["SecurityEffective"];
            car_control: string;
            car_control_reason?: string | null;
            /** @description `EncryptionStatus` (docs/API.md "Secrets & encryption"). */
            encryption: components["schemas"]["EncryptionStatus"];
            /** @description View-only mode in effect (the stored switch, or forced by APERTURE_VIEW_ONLY). */
            view_only: boolean;
            /** @description APERTURE_VIEW_ONLY=on: View-only mode can't be turned off (PUT /security does not exist). */
            view_only_locked: boolean;
            /** @description APERTURE_INTERNET_ACCESS=off: internet access is forced off. */
            internet_locked: boolean;
            /** @description APERTURE_ALLOW_UI_SECRETS=true: these switches can be changed here (else PUT answers 409 `env_only`). */
            ui_secrets: boolean;
        };
        /** @description `FsdSegment` in docs/API.md. */
        Segment: {
            /** Format: int64 */
            start_ms: number;
            /** Format: int64 */
            end_ms: number;
            /** Format: double */
            km: number;
        };
        /** @description `CostBreakdown` in docs/API.md. */
        SessionCost: {
            /**
             * Format: double
             * @description Rounded to cents. `None` when a per-kWh rate applies and no energy is known.
             */
            total?: number | null;
            /** Format: double */
            session_fee?: number | null;
            free_supercharging: boolean;
            /**
             * Format: double
             * @description Billed energy, `max(energy_used, energy_added)` (or the sample sum).
             */
            energy_kwh?: number | null;
            segments: components["schemas"]["CostSegment"][];
        };
        Settings: {
            teslamate: components["schemas"]["TeslaMateSettings"];
            app: components["schemas"]["AppSettings"];
            /** @description `enabled` | `disabled` */
            car_control: string;
            car_control_reason?: string | null;
            /** @description Allowlisted command names; `[]` when disabled. */
            car_commands: components["schemas"]["CarCommandName"][];
            /** @description View-only mode is on (Settings or APERTURE_VIEW_ONLY): the UI shows no edit controls. */
            view_only: boolean;
            /** @description TeslaMate schema check (docs/API.md "TeslaMate schema check"). */
            teslamate_schema: components["schemas"]["SchemaReport"];
            /** @description APERTURE_ALLOW_UI_SECRETS=true: API keys and Privacy & Security switches can be changed in Settings. */
            ui_secrets: boolean;
        };
        /**
         * @description `SetupState` in docs/API.md.
         * @enum {string}
         */
        SetupState: "unconfigured" | "teslamate" | "myteslamate" | "teslamateapi";
        /** @description `SetupStatus` in docs/API.md. */
        SetupStatus: {
            state: components["schemas"]["SetupState"];
            /** @description `PUT /api/v1/mirror/config` can work (no `DATABASE_*`, Aperture's own database, not set via env). */
            can_configure_mirror: boolean;
            /** @description The master key is loaded: the password/token can be saved. */
            encryption: boolean;
            /** @description View-only mode: nothing can be saved. */
            view_only: boolean;
        };
        SlowSession: {
            /** Format: int64 */
            charge_id: number;
            start_date: components["schemas"]["Iso"];
            place_name?: string | null;
            /** Format: int64 */
            geofence_id?: number | null;
            fast_charger_brand?: string | null;
            /** Format: double */
            start_battery_level?: number | null;
            /** Format: double */
            power_max_kw: number;
            /** Format: double */
            ratio_pct: number;
        };
        SmartCharge: {
            /** Format: int64 */
            car_id: number;
            settings: components["schemas"]["SmartChargeSettings"];
            status: components["schemas"]["SmartChargeStatus"];
            reason?: string | null;
            plan?: components["schemas"]["SmartChargePlan"] | null;
            automation: components["schemas"]["Automation"];
        };
        SmartChargePatch: {
            enabled?: boolean | null;
            /** Format: double */
            default_power_kw?: number | null;
            automation?: boolean | null;
            paused?: boolean | null;
            confirm?: boolean | null;
        };
        SmartChargePlan: {
            computed_at: components["schemas"]["Iso"];
            departure: components["schemas"]["Iso"];
            timezone: string;
            geofence: components["schemas"]["GeofenceRef"];
            /** Format: double */
            current_soc: number;
            /** Format: double */
            target_soc: number;
            /** Format: double */
            capacity_kwh: number;
            capacity_source: components["schemas"]["CapacitySource"];
            /** Format: double */
            power_kw: number;
            power_source: components["schemas"]["PowerSource"];
            /** Format: double */
            energy_needed_kwh: number;
            /** Format: double */
            charge_hours: number;
            windows: components["schemas"]["ChargeWindow"][];
            rates: components["schemas"]["RateSpan"][];
            /** Format: double */
            cost: number;
            /** Format: double */
            session_fee?: number | null;
            /** Format: double */
            charge_now_cost: number;
            /** Format: double */
            savings: number;
            start_at?: components["schemas"]["Iso"] | null;
            ready_at?: components["schemas"]["Iso"] | null;
            meets_target: boolean;
            /** Format: double */
            soc_at_departure: number;
            earliest_ready_at: components["schemas"]["Iso"];
            advice: string;
        };
        SmartChargeSettings: {
            /** Format: int64 */
            car_id: number;
            enabled: boolean;
            /** Format: double */
            default_power_kw: number;
            automation: boolean;
            paused: boolean;
            automation_enabled_by?: string | null;
            /** Format: date-time */
            automation_enabled_at?: string | null;
        };
        /** @enum {string} */
        SmartChargeStatus: "off" | "planner_off" | "not_at_scheduled_geofence" | "no_data" | "ready" | "planned";
        SocBand: {
            /** Format: double */
            p10: number;
            /** Format: double */
            p50: number;
            /** Format: double */
            p90: number;
        };
        SocCount: {
            /** Format: double */
            soc: number;
            /** Format: int64 */
            count: number;
        };
        /** @description `StationStats` in docs/API.md. */
        StationStats: {
            /** @description DCFC station name, else the Tesla bill's site name, else geofence name, else address, else "Unknown". */
            name: string;
            /** Format: int64 */
            geofence_id?: number | null;
            /**
             * Format: double
             * @description Of the most recent session.
             */
            latitude?: number | null;
            /** Format: double */
            longitude?: number | null;
            /** Format: int64 */
            sessions: number;
            /** Format: double */
            energy_added_kwh: number;
            /** Format: double */
            cost?: number | null;
            /**
             * Format: double
             * @description Over priced sessions only.
             */
            cost_per_kwh?: number | null;
            /** Format: double */
            duration_min: number;
            /**
             * Format: double
             * @description Σ added / Σ hours.
             */
            avg_power_kw?: number | null;
            /** Format: double */
            power_max_kw?: number | null;
            last_date: components["schemas"]["Iso"];
        };
        /** @description The short form embedded in `ChargeSummary.price_suggestion`. */
        SuggestionBrief: {
            /** Format: double */
            cost: number;
            /** Format: double */
            rate: number;
            unit: string;
            station_name: string;
            network?: string | null;
            status: components["schemas"]["PriceSuggestionStatus"];
            converted?: components["schemas"]["FxConverted"] | null;
        };
        /** @description `TeslaSyncResult` in docs/API.md. */
        SyncResult: {
            /** Format: int32 */
            fetched: number;
            /** Format: int32 */
            new: number;
            /** Format: int32 */
            matched: number;
            /** Format: int32 */
            applied: number;
            /** Format: int32 */
            unmatched: number;
            /** Format: int32 */
            skipped_manual: number;
            /** Format: int32 */
            needs_fx: number;
        };
        Target: {
            type: string;
            /** Format: int64 */
            id?: number | null;
        };
        /** @description `TariffPreview` in docs/API.md. */
        TariffPreview: {
            from: components["schemas"]["Iso"];
            to: components["schemas"]["Iso"];
            segments: components["schemas"]["PreviewSegment"][];
            hours: components["schemas"]["RateHours"][];
        };
        TariffPreviewInput: {
            schedule: components["schemas"]["RateSchedule"];
            /**
             * Format: date-time
             * @description Default: this week (ISO-8601).
             */
            from?: string | null;
            /**
             * Format: date-time
             * @description Default: `from` + 7 days; at most 31 days after `from`.
             */
            to?: string | null;
        };
        /** @description A stored session (`TeslaChargingSession` in docs/API.md). */
        TeslaChargingSession: {
            id: string;
            /** Format: int64 */
            car_id?: number | null;
            start: components["schemas"]["Iso"];
            end?: components["schemas"]["Iso"] | null;
            site_name?: string | null;
            location?: string | null;
            /** Format: double */
            total?: number | null;
            currency?: string | null;
            /** Format: double */
            energy_kwh?: number | null;
            /** Format: double */
            minutes?: number | null;
            fees: unknown;
            /** Format: int64 */
            charge_id?: number | null;
            /** Format: double */
            score?: number | null;
            status: string;
            /** Format: double */
            applied_cost?: number | null;
            fx?: unknown;
            has_invoice: boolean;
            fetched_at: components["schemas"]["Iso"];
        };
        /** @description `TeslaFleetSettings` in docs/API.md. */
        TeslaFleetSettings: {
            provider: components["schemas"]["TeslaProviderId"];
            client_id?: string | null;
            import_charging: boolean;
            overwrite_manual: boolean;
            fsd_enabled: boolean;
            /** Format: int32 */
            daily_call_cap: number;
            backfill_from?: string | null;
            providers: components["schemas"]["ProviderInfo"][];
            token: components["schemas"]["TeslaTokenView"];
            writable: boolean;
            state_dir: string;
            internet_access: boolean;
            ultra_secure_locked: boolean;
        };
        /** @description PUT body. Tokens are handled by the API layer (write-only). */
        TeslaFleetSettingsInput: {
            provider?: components["schemas"]["TeslaProviderId"] | null;
            client_id?: string | null;
            import_charging?: boolean | null;
            overwrite_manual?: boolean | null;
            fsd_enabled?: boolean | null;
            /** Format: int32 */
            daily_call_cap?: number | null;
            /** Format: date */
            backfill_from?: string | null;
            token?: string | null;
            clear_token?: boolean | null;
        };
        /** @description `TeslaFleetStatus` in docs/API.md. */
        TeslaFleetStatus: {
            provider: components["schemas"]["TeslaProviderId"];
            configured: boolean;
            blocked?: string | null;
            running: boolean;
            last_sync?: components["schemas"]["Iso"] | null;
            last_result?: components["schemas"]["SyncResult"] | null;
            last_error?: string | null;
            backfill_done: boolean;
            synced_through?: components["schemas"]["Iso"] | null;
            /** Format: int32 */
            calls_today: number;
            /** Format: int32 */
            daily_call_cap: number;
            retry_after?: components["schemas"]["Iso"] | null;
            sessions: components["schemas"]["Counts"];
            fsd: components["schemas"]["FsdStatus"];
        };
        /** @description `TeslaFleetTestResult` in docs/API.md. */
        TeslaFleetTestResult: {
            ok: boolean;
            provider: components["schemas"]["TeslaProviderId"];
            vehicles: number;
            matched_cars: number;
        };
        TeslaMateSettings: {
            unit_of_length: string;
            unit_of_temperature: string;
            preferred_range: string;
            language: string;
        };
        /**
         * @description `FleetProviderId` in docs/API.md.
         * @enum {string}
         */
        TeslaProviderId: "none" | "myteslamate" | "teslemetry" | "tesla_na" | "tesla_eu" | "tesla_cn";
        /** @description `TeslaRematchResult` in docs/API.md. */
        TeslaRematchResult: {
            /** Format: int32 */
            sessions: number;
            /** Format: int32 */
            matched: number;
            /** Format: int32 */
            applied: number;
            /** Format: int32 */
            unmatched: number;
        };
        TeslaSessions: {
            items: components["schemas"]["TeslaChargingSession"][];
        };
        TeslaSyncInput: {
            /** @description Restart the history import from `backfill_from`. */
            backfill?: boolean | null;
        };
        TeslaTokenView: {
            configured: boolean;
            source?: components["schemas"]["KeySource"] | null;
            last4?: string | null;
        };
        TodayPrice: {
            source: components["schemas"]["PriceSource"];
            /** Format: double */
            per_l: number;
            /** Format: double */
            per_gal: number;
            /** Format: date */
            week?: string | null;
            /** Format: date */
            fx_date?: string | null;
            fallback_reason?: string | null;
        };
        ToolActivity: {
            id: string;
            name: string;
            label: string;
            ok?: boolean | null;
        };
        TopPlace: {
            name: string;
            /** Format: int64 */
            geofence_id?: number | null;
            /** Format: int32 */
            visits: number;
        };
        TrendPoint: {
            /** @description Month (UTC). */
            start: components["schemas"]["Iso"];
            /** Format: int64 */
            sessions: number;
            /** Format: double */
            avg_power_kw?: number | null;
            /** Format: double */
            power_max_kw?: number | null;
            /** Format: double */
            cost_per_kwh?: number | null;
        };
        TripDetail: components["schemas"]["TripSummary"] & {
            legs: components["schemas"]["TripLeg"][];
            /** @description Path points (see `PathPoint` in docs/API.md) */
            path: (number | null)[][];
        };
        TripLeg: {
            drive: components["schemas"]["DriveSummary"];
            /** @enum {string} */
            kind: "drive";
        } | {
            charge: components["schemas"]["ChargeSummary"];
            /** @enum {string} */
            kind: "charge";
        };
        TripList: {
            items: components["schemas"]["TripSummary"][];
        };
        TripSummary: {
            /** Format: int64 */
            id: number;
            /** Format: int64 */
            car_id: number;
            start_date: components["schemas"]["Iso"];
            end_date: components["schemas"]["Iso"];
            /** Format: double */
            duration_min: number;
            /** Format: double */
            driving_min: number;
            /** Format: double */
            charging_min: number;
            start: components["schemas"]["Place"];
            end: components["schemas"]["Place"];
            farthest: components["schemas"]["Place"];
            /** Format: double */
            distance_km: number;
            /** Format: double */
            energy_kwh: number;
            /** Format: double */
            efficiency_wh_km?: number | null;
            /** Format: double */
            charged_kwh: number;
            /** Format: double */
            cost?: number | null;
            /** Format: int32 */
            drives: number;
            /** Format: int32 */
            charging_stops: number;
            /** Format: int32 */
            dc_stops: number;
            /** Format: double */
            start_battery_level?: number | null;
            /** Format: double */
            end_battery_level?: number | null;
            drive_ids: number[];
            charge_ids: number[];
        };
        TypicalPoint: {
            /** Format: double */
            soc: number;
            /**
             * Format: double
             * @description Median of the sessions' bin values.
             */
            power_kw: number;
            /** Format: int64 */
            sessions: number;
        };
        VampireDrain: {
            /** Format: int64 */
            car_id: number;
            /** Format: double */
            min_hours: number;
            totals: components["schemas"]["VampireTotals"];
            rates: components["schemas"]["DrainRates"];
            periods: components["schemas"]["IdlePeriod"][];
        };
        VampireTotals: {
            /** Format: int32 */
            periods: number;
            /** Format: double */
            hours: number;
            /** Format: double */
            range_lost_km: number;
            /** Format: double */
            soc_lost: number;
            /** Format: double */
            energy_kwh: number;
            /** Format: double */
            per_day_km?: number | null;
            /** Format: double */
            per_day_pct?: number | null;
            /** Format: double */
            per_day_kwh?: number | null;
            /** Format: double */
            asleep_pct?: number | null;
        };
        /** @description `VehicleClass` in docs/API.md. */
        VehicleClass: {
            id: components["schemas"]["ClassId"];
            label: string;
            /**
             * Format: double
             * @description Combined EPA rating, miles per US gallon.
             */
            mpg: number;
            /** Format: double */
            l_per_100km: number;
            grade: components["schemas"]["FuelGrade"];
            examples: string;
            tesla_models: string[];
        };
        /** @description `PUT /api/v1/cars/{id}/vehicle` body. */
        VehicleInput: {
            /**
             * Format: date
             * @description `YYYY-MM-DD`, or `null` to use the detected date.
             */
            delivery_date?: string | null;
        };
        /** @enum {string} */
        VehicleMode: "auto" | "class" | "custom";
        /** @description `VehicleProfile` in docs/API.md. Never contains the full VIN. */
        VehicleProfile: {
            /** Format: int64 */
            car_id: number;
            name?: string | null;
            vin_masked?: string | null;
            model_name?: string | null;
            /** Format: int32 */
            model_year?: number | null;
            factory?: string | null;
            drive_unit?: string | null;
            battery?: string | null;
            chemistry: components["schemas"]["Chemistry"];
            chemistry_source?: string | null;
            vehicle_class?: string | null;
            trim_badging?: string | null;
            marketing_name?: string | null;
            wheel_type?: string | null;
            decode?: components["schemas"]["VinDecode"] | null;
            spec?: components["schemas"]["VehicleSpec"] | null;
            wheels?: components["schemas"]["WheelSpec"] | null;
            nhtsa?: components["schemas"]["NhtsaDecode"] | null;
        };
        /** @description `PUT /api/v1/cars/{id}/profile` body. */
        VehicleProfileInput: {
            /** @description Trimmed; empty becomes null. At most 40 characters, no control characters, no `<` or `>`. */
            nickname?: string | null;
            /**
             * @description Trimmed; empty becomes null. At most 500 characters; newlines allowed, other control characters
             *     and `<` / `>` not.
             */
            note?: string | null;
        };
        /** @description `VehicleReport` in docs/API.md. */
        VehicleReport: {
            profile: components["schemas"]["VehicleProfile"];
            advice: components["schemas"]["ChargeAdvice"];
            charging_curve: components["schemas"]["ChargingCurveCheck"];
            efficiency: components["schemas"]["EfficiencyCheck"];
            warranty?: components["schemas"]["WarrantyStatus"] | null;
            battery: components["schemas"]["BatteryBrief"];
            delivery_override?: string | null;
            settings: components["schemas"]["VehicleSettings"];
            nhtsa_error?: string | null;
        };
        /** @description Both NHTSA lookups are off by default (they send data to a public US government API). */
        VehicleSettings: {
            /** @description "Decode VIN with NHTSA" (sends the VIN to vpic.nhtsa.dot.gov). */
            nhtsa_vin_decode?: boolean;
            /** @description "Check recalls" (sends make, model and year to api.nhtsa.gov). */
            nhtsa_recalls?: boolean;
        };
        VehicleSettingsPatch: {
            nhtsa_vin_decode?: boolean | null;
            nhtsa_recalls?: boolean | null;
        };
        VehicleSpec: {
            id: string;
            label: string;
            /** Format: double */
            usable_kwh: number;
            chemistry: components["schemas"]["Chemistry"];
            /** Format: double */
            epa_range_km?: number | null;
            /**
             * Format: double
             * @description Battery side: usable capacity / EPA range.
             */
            rated_wh_km?: number | null;
            /** Format: double */
            peak_dc_kw?: number | null;
            battery_warranty: components["schemas"]["Warranty"];
            drive_unit_warranty: components["schemas"]["Warranty"];
            confidence: components["schemas"]["Confidence"];
            sources: string[];
            matched_on: string[];
        };
        /** @enum {string} */
        Verdict: "yes" | "tight" | "charge_first" | "stop_needed";
        /** @description One decoded VIN position (or group of positions). */
        VinCode: {
            code: string;
            /** @description `"unknown"` when the code is not in the reviewed tables. */
            label: string;
            known: boolean;
        };
        /** @description The decode of one VIN. It never contains the VIN itself. */
        VinDecode: {
            valid_format: boolean;
            check_digit_ok: boolean;
            manufacturer: components["schemas"]["VinCode"];
            region?: string | null;
            model: components["schemas"]["VinCode"];
            body: components["schemas"]["VinCode"];
            restraints: components["schemas"]["VinCode"];
            battery: components["schemas"]["VinCode"];
            chemistry_hint: components["schemas"]["Chemistry"];
            drive_unit: components["schemas"]["VinCode"];
            /** Format: int32 */
            motors?: number | null;
            /** Format: int32 */
            model_year?: number | null;
            plant: components["schemas"]["VinCode"];
        };
        /** @description The fields Aperture keeps from a vPIC decode (never the VIN). */
        VpicData: {
            make?: string | null;
            model?: string | null;
            /** Format: int32 */
            model_year?: number | null;
            series?: string | null;
            trim?: string | null;
            body_class?: string | null;
            drive_type?: string | null;
            plant_city?: string | null;
            plant_country?: string | null;
            electrification_level?: string | null;
            battery_type?: string | null;
            /** Format: double */
            battery_kwh?: number | null;
            error_code?: string | null;
        };
        Warranty: {
            /** Format: int32 */
            years: number;
            /**
             * Format: double
             * @description `None` = unlimited distance.
             */
            km?: number | null;
            /** Format: double */
            min_retention_pct?: number | null;
        };
        WarrantyItem: {
            /** Format: int32 */
            years: number;
            /** Format: double */
            km?: number | null;
            ends_on: string;
            /** Format: int64 */
            days_left: number;
            /** Format: double */
            km_left?: number | null;
            active: boolean;
        };
        WarrantyStatus: {
            delivery_date: string;
            /** @description `override` (Settings) | `teslamate` (earliest TeslaMate data). */
            delivery_source: string;
            /** Format: double */
            odometer_km?: number | null;
            battery: components["schemas"]["WarrantyItem"];
            drive_unit: components["schemas"]["WarrantyItem"];
        };
        WeekPrice: {
            /** Format: date */
            week: string;
            /** Format: double */
            usd_per_gal: number;
        };
        WeekTime: {
            /** @description `mon` … `sun` */
            day: string;
            /** @description `HH:MM`, 00:00..23:59 */
            time: string;
        };
        WheelSpec: {
            wheel_type: string;
            /** Format: int32 */
            diameter_in?: number | null;
            tyre_front?: string | null;
            tyre_rear?: string | null;
            confidence: components["schemas"]["Confidence"];
        };
    };
    responses: never;
    parameters: never;
    requestBodies: never;
    headers: never;
    pathItems: never;
}
export type $defs = Record<string, never>;
export interface operations {
    commands_execute: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Car id */
                id: number;
                /** @description Command name */
                command: components["schemas"]["CarCommandName"];
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CarCommandRequest"];
            };
        };
        responses: {
            /** @description The car accepted (or refused) the command */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CommandResult"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description Car control is not enabled, or no such car/command */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `vehicle_controls_blocked` (Ultra Secure, View-only or switched off) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    commands_log: {
        parameters: {
            query?: {
                /** @description 1..500, default 50. */
                limit?: number;
                car_id?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Audit log entries */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CommandLogEntry"][];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description Car control is not enabled */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    system_health: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Health */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Health"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    auth_login: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["LoginBody"];
            };
        };
        responses: {
            /** @description Signed in */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Me"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description Wrong password */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    auth_me: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The current user */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Me"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description Not signed in */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    auth_logout: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Signed out */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    settings_get_settings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Settings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    settings_put_settings: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AppSettingsPatch"];
            };
        };
        responses: {
            /** @description Settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Settings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    settings_get_security: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Security settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SecuritySettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    settings_put_security: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SecurityPatch"];
            };
        };
        responses: {
            /** @description Security settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SecuritySettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `env_only` (no APERTURE_ALLOW_UI_SECRETS), `ultra_secure_locked` (APERTURE_ULTRA_SECURE forbids loosening) or `internet_locked` (APERTURE_INTERNET_ACCESS=off) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    system_map_config: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Map config */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MapConfig"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    cars_list: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Cars */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Car"][];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    cars_put_profile: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["VehicleProfileInput"];
            };
        };
        responses: {
            /** @description The car with its new profile */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Car"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such car */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description Profile storage unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    garage_summary: {
        parameters: {
            query?: {
                /**
                 * @description Comma-separated car ids (at most 100, duplicates ignored); default every car.
                 * @example 1,2
                 */
                car_ids?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Garage summary */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["GarageSummary"];
                };
            };
            /** @description Malformed car_ids */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description A listed id is not a car */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    garage_drive_stats: {
        parameters: {
            query?: {
                /**
                 * @description Comma-separated car ids (at most 100, duplicates ignored); default every car.
                 * @example 1,2
                 */
                car_ids?: string;
                from?: string;
                to?: string;
                /** @description Default `month`. */
                bucket?: "day" | "week" | "month" | "year";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Drive statistics */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["GarageDriveStats"];
                };
            };
            /** @description Malformed car_ids */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description A listed id is not a car */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    garage_charge_stats: {
        parameters: {
            query?: {
                /**
                 * @description Comma-separated car ids (at most 100, duplicates ignored); default every car.
                 * @example 1,2
                 */
                car_ids?: string;
                from?: string;
                to?: string;
                /** @description Default `month`. */
                bucket?: "day" | "week" | "month" | "year";
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Charging statistics */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["GarageChargeStats"];
                };
            };
            /** @description Malformed car_ids */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description A listed id is not a car */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    cars_state: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Live state */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["LiveState"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such car */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    cars_summary: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Summary */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CarSummary"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such car */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    cars_get_departure: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Plan */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DeparturePlan"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    cars_put_departure: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["DeparturePlanInput"];
            };
        };
        responses: {
            /** @description The saved plan */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DeparturePlan"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    cars_get_smart_charge: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Smart charge */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SmartCharge"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    cars_put_smart_charge: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SmartChargePatch"];
            };
        };
        responses: {
            /** @description Smart charge */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SmartCharge"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    drives_list: {
        parameters: {
            query?: {
                /** @description Inclusive start (ISO-8601). */
                from?: string;
                /** @description Exclusive end (ISO-8601). */
                to?: string;
                /** @description 1..500, default 50. */
                limit?: number;
                /** @description Opaque `next_cursor` from the previous page. */
                cursor?: string;
                /** @description Only drives starting or ending in this geofence. */
                geofence_id?: number;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of drives */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Page_DriveSummary"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    drives_stats: {
        parameters: {
            query?: {
                from?: string;
                to?: string;
                geofence_id?: number;
                /** @description Default `month`. */
                bucket?: "day" | "week" | "month" | "year";
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Drive statistics */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DriveStats"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    drives_detail: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Drive id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The drive */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DriveDetail"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such drive */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    charges_list: {
        parameters: {
            query?: {
                from?: string;
                to?: string;
                /** @description 1..500, default 50. */
                limit?: number;
                /** @description Opaque `next_cursor` from the previous page. */
                cursor?: string;
                geofence_id?: number;
                kind?: "ac" | "dc";
                /** @description Only sessions of this charging network (a `NetworkKey`; filtered after classification). */
                network?: string;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description A page of charging sessions */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Page_ChargeSummary"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    charges_stats: {
        parameters: {
            query?: {
                from?: string;
                to?: string;
                geofence_id?: number;
                kind?: "ac" | "dc";
                /** @description Default `month`. */
                bucket?: "day" | "week" | "month" | "year";
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Charging statistics */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ChargeStats"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    charges_networks: {
        parameters: {
            query?: {
                from?: string;
                to?: string;
                /** @description Default `month`. */
                bucket?: "day" | "week" | "month" | "year";
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Per-network spend, energy and stations */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ChargingNetworks"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    charges_network_curve: {
        parameters: {
            query?: {
                /** @description Inclusive start (ISO-8601). */
                from?: string;
                /** @description Exclusive end (ISO-8601). */
                to?: string;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
                /** @description Network key */
                key: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The network's charging curve (empty arrays when it has no sessions in the window) */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["NetworkCurve"];
                };
            };
            /** @description Invalid network key */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    charges_detail: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Charge id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The session */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ChargeDetail"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such charge */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    charges_patch: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Charge id */
                id: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ChargeCostPatch"];
            };
        };
        responses: {
            /** @description The updated session */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ChargeSummary"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such charge */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    drivers_list: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Drivers */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Driver"][];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    drivers_create: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["DriverInput"];
            };
        };
        responses: {
            /** @description The new driver */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Driver"];
                };
            };
            /** @description Invalid input */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    drivers_update: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Driver id */
                id: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["DriverInput"];
            };
        };
        responses: {
            /** @description The driver */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Driver"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such driver */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    drivers_delete: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Driver id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Deleted */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such driver */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `driver_has_assignments` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    drivers_clock_in: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Driver id */
                id: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ClockInInput"];
            };
        };
        responses: {
            /** @description The open assignment */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DriverAssignment"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such driver or car */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `driver_clocked_in`, `car_in_use`, `driver_inactive` or `assignment_overlap` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    drivers_clock_out: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Driver id */
                id: number;
            };
            cookie?: never;
        };
        /** @description Optional */
        requestBody?: {
            content: {
                "application/json": components["schemas"]["ClockOutInput"] | null;
            };
        };
        responses: {
            /** @description The closed assignment */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DriverAssignment"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such driver */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `not_clocked_in` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    drivers_list_assignments: {
        parameters: {
            query?: {
                driver_id?: number;
                car_id?: number;
                /** @description Only assignments ending after this instant (ISO-8601). */
                from?: string;
                /** @description Only assignments starting before this instant (ISO-8601). */
                to?: string;
                /** @description 1..500, default 50. */
                limit?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Assignments */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AssignmentList"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    drivers_create_assignment: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AssignmentInput"];
            };
        };
        responses: {
            /** @description The assignment */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DriverAssignment"];
                };
            };
            /** @description Invalid input (end not after start) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such driver or car */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `assignment_overlap` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    drivers_delete_assignment: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Assignment id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Deleted */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such assignment */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    drivers_car_driver: {
        parameters: {
            query?: {
                /** @description ISO-8601 instant; default now. */
                at?: string;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Driver and assignment (both null when nobody was assigned) */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CarDriver"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such car */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    dcfc_get_suggestion: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Charge id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The suggestion */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PriceSuggestion"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No suggestion */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    dcfc_accept: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Charge id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The suggestion */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PriceSuggestion"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No suggestion */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `invalid_status`, `cost_already_set` or `cost_changed` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    dcfc_reject: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Charge id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The suggestion */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PriceSuggestion"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No suggestion */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `invalid_status`, `cost_already_set` or `cost_changed` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    dcfc_undo: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Charge id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The suggestion */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PriceSuggestion"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No suggestion */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `invalid_status`, `cost_already_set` or `cost_changed` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    dcfc_get_settings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DcfcSettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    dcfc_put_settings: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["DcfcSettingsInput"];
            };
        };
        responses: {
            /** @description Settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DcfcSettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `env_only`, `key_set_via_env` or `state_not_writable` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    dcfc_test: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The key works */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DcfcTestResult"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `dcfc_unavailable` */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    dcfc_status: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Status */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DcfcStatus"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    dcfc_sync: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Started */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DcfcStatus"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    ai_get_settings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Ion settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiSettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    ai_put_settings: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AiSettingsInput"];
            };
        };
        responses: {
            /** @description Ion settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiSettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `env_only`, `key_set_via_env` or `state_not_writable` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    ai_chat: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ChatInput"];
            };
        };
        responses: {
            /** @description Server-sent events */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "text/event-stream": string;
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    ai_list_conversations: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Conversations */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiConversation"][];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    ai_get_conversation: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Conversation id */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The conversation */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiConversationDetail"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such conversation */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    ai_delete_conversation: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Conversation id */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Deleted */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such conversation */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    ai_list_proposals: {
        parameters: {
            query?: {
                /** @description Default `all`. */
                status?: "all" | "pending" | "applied" | "dismissed" | "undone" | "expired";
                conversation_id?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Proposals */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiProposal"][];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    ai_apply_proposal: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Proposal id */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The proposal */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiProposal"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such proposal */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description The proposal is not in a state that allows this */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    ai_dismiss_proposal: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Proposal id */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The proposal */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiProposal"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such proposal */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description The proposal is not in a state that allows this */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    ai_undo_proposal: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Proposal id */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The proposal */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiProposal"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such proposal */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description The proposal is not in a state that allows this */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    ai_audit: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Audit entries */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiAuditEntry"][];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    ai_list_clients: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Clients */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["McpClient"][];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    ai_create_client: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["McpClientInput"];
            };
        };
        responses: {
            /** @description Created */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["McpClientCreated"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    ai_revoke_client: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description MCP client id */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Revoked */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such active client */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    geofences_list: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Geofences */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Geofence"][];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    geofences_create: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["GeofenceInput"];
            };
        };
        responses: {
            /** @description Created */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Geofence"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `geofences_read_only`: writes are off in the TeslaMateApi (synced mirror) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description TeslaMateApi failed (synced mirror) */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    geofences_impact: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["GeofenceInput"];
            };
        };
        responses: {
            /** @description Impact */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["GeofenceImpact"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    geofences_update: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Geofence id */
                id: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["GeofenceInput"];
            };
        };
        responses: {
            /** @description Updated */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Geofence"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such geofence */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `geofences_read_only`: writes are off in the TeslaMateApi (synced mirror) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description TeslaMateApi failed (synced mirror) */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    geofences_delete: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Geofence id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Deleted */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such geofence */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `geofences_read_only`: writes are off in the TeslaMateApi (synced mirror) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description TeslaMateApi failed (synced mirror) */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    geofences_copy_to_teslamate: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Geofence id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The geofence under TeslaMate's id */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Geofence"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such geofence */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `geofence_sync_unavailable` / `geofences_read_only` / `already_in_teslamate` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description TeslaMateApi failed */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    geofences_recalculate: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Geofence id */
                id: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RecalcInput"];
            };
        };
        responses: {
            /** @description Result */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RecalcResult"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such geofence */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    geofences_get_tariff: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Geofence id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Tariff */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["GeofenceTariff"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No schedule */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    geofences_put_tariff: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Geofence id */
                id: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["GeofenceTariffInput"];
            };
        };
        responses: {
            /** @description Tariff */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["GeofenceTariff"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such geofence */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `geofences_read_only`: writes are off in the TeslaMateApi (synced mirror) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description TeslaMateApi failed (synced mirror) */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    geofences_delete_tariff: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Geofence id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Deleted */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No schedule */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `geofences_read_only`: writes are off in the TeslaMateApi (synced mirror) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description TeslaMateApi failed (synced mirror) */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    geofences_preview_tariff: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TariffPreviewInput"];
            };
        };
        responses: {
            /** @description Preview */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TariffPreview"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    drives_heatmap: {
        parameters: {
            query?: {
                from?: string;
                to?: string;
                /** @description Comma-separated drive ids (at most 10000). */
                drive_ids?: string;
                /** @description H3 resolution 6..11 (default: `AppSettings.heatmap_default_resolution`). */
                resolution?: number;
                /** @description Default `energy`. */
                metric?: "energy" | "efficiency";
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Heatmap cells */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Heatmap"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    insights_get_settings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["InsightSettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    insights_put_settings: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["InsightSettingsPatch"];
            };
        };
        responses: {
            /** @description The new settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["InsightSettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    insights_get_fuel: {
        parameters: {
            query?: {
                /** @description Price the comparison for this car. */
                car_id?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Fuel status */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FuelStatus"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    insights_put_fuel: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["FuelInput"];
            };
        };
        responses: {
            /** @description Fuel status */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FuelStatus"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `env_only`, `key_set_via_env` or `state_not_writable` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    insights_sync_fuel: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Started */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FuelStatus"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    insights_battery: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Battery health */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["BatteryHealth"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    insights_vampire: {
        parameters: {
            query?: {
                /** @description Inclusive start (ISO-8601). */
                from?: string;
                /** @description Exclusive end (ISO-8601). */
                to?: string;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Vampire drain */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["VampireDrain"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    insights_energy: {
        parameters: {
            query?: {
                /** @description Inclusive start (ISO-8601). */
                from?: string;
                /** @description Exclusive end (ISO-8601). */
                to?: string;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Energy breakdown */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EnergyBreakdown"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    insights_savings: {
        parameters: {
            query?: {
                /** @description Inclusive start (ISO-8601). */
                from?: string;
                /** @description Exclusive end (ISO-8601). */
                to?: string;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Savings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Savings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    insights_recap: {
        parameters: {
            query?: {
                /** @description `YYYY` (2000..2100). */
                year?: string;
                /** @description `YYYY-MM`. */
                month?: string;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Recap */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Recap"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    insights_trips: {
        parameters: {
            query?: {
                /** @description Inclusive start (ISO-8601). */
                from?: string;
                /** @description Exclusive end (ISO-8601). */
                to?: string;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Trips */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TripList"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    insights_trip: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Id of the trip's first drive */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The trip */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TripDetail"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No trip starts with this drive */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    vehicle_report: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The profile */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["VehicleReport"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such car */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    vehicle_put: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["VehicleInput"];
            };
        };
        responses: {
            /** @description The profile */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["VehicleReport"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such car */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    vehicle_recalls: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Recalls */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RecallList"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such car */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    vehicle_get_settings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["VehicleSettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    vehicle_put_settings: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["VehicleSettingsPatch"];
            };
        };
        responses: {
            /** @description The new settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["VehicleSettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    range_places: {
        parameters: {
            query?: {
                /** @description Search text (place, geofence or address name), ≤ 100 characters. */
                q?: string;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Matching places */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PlaceHit"][];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    range_predict: {
        parameters: {
            query?: {
                lat?: number;
                lon?: number;
                /** @description Label for a `lat`/`lon` destination, ≤ 120 characters. */
                label?: string;
                geofence_id?: number;
                address_id?: number;
                drive_id?: number;
                origin_lat?: number;
                origin_lon?: number;
                /** @description Starting state of charge, 1..100 %. */
                start_soc?: number;
                /** @description Outside temperature, -40..55 °C. */
                temp_c?: number;
                round_trip?: boolean;
                /** @description Arrival reserve, 0..50 %. */
                reserve_pct?: number;
                climate?: boolean;
                /** @description Road distance factor over the straight line, 1..2. */
                detour?: number;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The prediction */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RangePrediction"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    parking_stays: {
        parameters: {
            query?: {
                from?: string;
                to?: string;
                /** @description Stays: 1..500 (default 100); spots: 1..50 (default 10). */
                limit?: number;
                /** @description Heatmap only: H3 resolution 6..11. */
                resolution?: number;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Stays */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Items_ParkingStay"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    parking_heatmap: {
        parameters: {
            query?: {
                from?: string;
                to?: string;
                /** @description Stays: 1..500 (default 100); spots: 1..50 (default 10). */
                limit?: number;
                /** @description Heatmap only: H3 resolution 6..11. */
                resolution?: number;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Heatmap cells */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ParkingHeatmap"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    parking_spots: {
        parameters: {
            query?: {
                from?: string;
                to?: string;
                /** @description Stays: 1..500 (default 100); spots: 1..50 (default 10). */
                limit?: number;
                /** @description Heatmap only: H3 resolution 6..11. */
                resolution?: number;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Spots */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Items_ParkingSpot"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    parking_get_settings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ParkingSettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    parking_put_settings: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ParkingSettingsPatch"];
            };
        };
        responses: {
            /** @description The new settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ParkingSettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    notifications_get_settings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["NotificationSettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    notifications_put_settings: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NotificationSettingsInput"];
            };
        };
        responses: {
            /** @description Settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["NotificationSettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `env_only`, `set_via_env` or `state_not_writable` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    notifications_test: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Delivered */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["NotificationTestResult"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `notify_failed` */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    connectivity_get: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Providers */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Connectivity"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    connectivity_sync_rivianmate: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Started */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["Connectivity"];
                };
            };
            /** @description RivianMate is not configured */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    tesla_get_settings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TeslaFleetSettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    tesla_put_settings: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TeslaFleetSettingsInput"];
            };
        };
        responses: {
            /** @description Settings */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TeslaFleetSettings"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `env_only`, `key_set_via_env` or `state_not_writable` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    tesla_test: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The token works */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TeslaFleetTestResult"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `tesla_unavailable` */
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    tesla_status: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Status */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TeslaFleetStatus"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    tesla_sync: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: {
            content: {
                "application/json": components["schemas"]["TeslaSyncInput"] | null;
            };
        };
        responses: {
            /** @description Started */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TeslaFleetStatus"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    tesla_rematch: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Result */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TeslaRematchResult"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    tesla_sessions: {
        parameters: {
            query?: {
                status?: "applied" | "matched" | "unmatched" | "ambiguous" | "skipped_manual" | "needs_fx" | "no_car";
                /** @description 1..500, default 50. */
                limit?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Sessions */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TeslaSessions"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    tesla_drive_fsd: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Drive id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description FSD share */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DriveFsd"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such drive */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    tesla_insights_fsd: {
        parameters: {
            query?: {
                /** @description Inclusive start (ISO-8601). */
                from?: string;
                /** @description Exclusive end (ISO-8601). */
                to?: string;
            };
            header?: never;
            path: {
                /** @description Car id */
                id: number;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description FSD summary */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FsdSummary"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No such car */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    mirror_setup_status: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Setup status */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SetupStatus"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    mirror_status: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Mirror status */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MirrorStatus"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    mirror_sync: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Started */
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MirrorStatus"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No mirror is configured */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description A run is already active */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    mirror_test: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["MirrorConfigInput"];
            };
        };
        responses: {
            /** @description Test result */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MirrorTestResult"];
                };
            };
            /** @description `invalid_request` or `egress_blocked` */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    mirror_put_mirror_config: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["MirrorConfigInput"];
            };
        };
        responses: {
            /** @description Mirror status */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MirrorStatus"];
                };
            };
            /** @description `invalid_request`, `egress_blocked` or `mirror_test_failed` */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `set_via_env`, `teslamate_mode`, `no_app_database`, `mirror_not_empty`, `busy`, `not_a_mirror_database`, `encryption_key_missing` or `state_not_writable` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    mirror_delete_mirror_config: {
        parameters: {
            query?: never;
            header: {
                /** @description CSRF guard; must be `1`. */
                "X-Aperture": "1";
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Mirror status */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MirrorStatus"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `csrf` (missing `X-Aperture: 1`) or `view_only` (View-only mode is on) */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description No config is saved in Settings */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `set_via_env` or `busy` */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `payload_too_large`: the body is over the limit (64 KiB) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unsupported_media_type`: a body that is not `application/json` */
            415: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
    stream_stream: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Server-sent events: `event: state` with a `LiveEvent` JSON body */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "text/event-stream": components["schemas"]["LiveEvent"];
                };
            };
            /** @description `invalid_request`: the request does not match this contract (unknown field, out-of-range value, …) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `unauthorized`: not signed in (body carries `auth_mode`) */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `rate_limited`: too many requests from this client (see `Retry-After`) */
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
            /** @description `internal`: an internal error (details are only logged) */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ApiError"];
                };
            };
        };
    };
}
