-- The gateway of the browser game (`crate::gateway`) in the metrics of each minute: its
-- connections open at the minute, and the bytes of the datagrams it carried during it, both ways.
-- NULL in the minutes before it.
ALTER TABLE metrics_minute
    ADD COLUMN gateway_open integer,
    ADD COLUMN gateway_bytes bigint;
