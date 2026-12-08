use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        ALTER TABLE chambers ADD COLUMN kind TEXT NOT NULL DEFAULT 'chamber'
            CHECK (kind IN ('chamber', 'storage', 'terminal'));

        -- Physical catalogue from registros_camaras, migration 20261128182310_current_integrity.
        WITH catalog(code, name, archived, kind) AS (VALUES
            ('villarroya-01-01-1', 'ALMACÉN GENERAL', false, 'storage'),
            ('villarroya-01-01-101', '101 Recepcion', false, 'chamber'),
            ('villarroya-01-01-102', '102 Salado', false, 'chamber'),
            ('villarroya-01-01-103', '103 Postsalado/Secado', false, 'chamber'),
            ('villarroya-01-01-104', '104 Secado / Postsalado', false, 'chamber'),
            ('villarroya-01-01-105', '105 Fuera de uso', true, 'chamber'),
            ('villarroya-01-01-106', '106 Fuera de uso', true, 'chamber'),
            ('villarroya-01-01-107', '107 Fuera de uso', true, 'chamber'),
            ('villarroya-01-01-108', '108 Producto terminado', false, 'storage'),
            ('villarroya-01-01-301', '301 Fuera de uso', true, 'chamber'),
            ('villarroya-01-01-302', '302 Calentador', false, 'chamber'),
            ('villarroya-01-01-303', '303 Secado Natural/Calentador', false, 'chamber'),
            ('villarroya-01-01-304', '304 Calentador', false, 'chamber'),
            ('villarroya-01-01-305', '305 Fuera de uso', true, 'chamber'),
            ('villarroya-01-01-306', '306 Fuera de uso', true, 'chamber'),
            ('villarroya-01-01-307', '307 Fuera de uso', true, 'chamber'),
            ('villarroya-01-01-308', '308 Fuera de uso', true, 'chamber'),
            ('villarroya-01-01-309', '309 Postsalado', false, 'chamber'),
            ('villarroya-01-01-310', '310 Postsalado', false, 'chamber'),
            ('villarroya-01-01-311', '311 Postsalado', false, 'chamber'),
            ('villarroya-01-01-312', '312 Fuera de uso', true, 'chamber'),
            ('villarroya-01-01-313', '313 Secadero Natural Grande', false, 'chamber'),
            ('villarroya-01-01-401', '401 Fuera de uso', true, 'chamber'),
            ('villarroya-01-01-402', '402 Fuera de uso', true, 'chamber'),
            ('villarroya-01-01-403', '403 Secado Natural/Calentador', false, 'chamber'),
            ('villarroya-01-01-404', '404 Secado Natural/Calentador', false, 'chamber'),
            ('villarroya-01-01-405', '405 Secado Natural/Calentador', false, 'chamber'),
            ('villarroya-01-01-406', '406 Postsalado', false, 'chamber'),
            ('villarroya-01-01-407', '407 Postsalado', false, 'chamber'),
            ('villarroya-01-01-408', '408 Postsalado', false, 'chamber'),
            ('villarroya-01-01-409', '409 Secado Natural', false, 'chamber'),
            ('villarroya-01-01-410', '410 Secado Natural', false, 'chamber'),
            ('villarroya-01-01-411', '411 Secado Natural', false, 'chamber'),
            ('villarroya-01-01-412', '412 Secado Natural', false, 'chamber'),
            ('villarroya-01-01-413', '413 Secado Natural Grande', false, 'chamber'),
            ('villarroya-01-01-501', '501 Cuarto de limpieza', false, 'storage'),
            ('villarroya-01-01-502', '502 Almacenes', false, 'storage'),
            ('finalizado', 'Finalizado', false, 'terminal')
        )
        INSERT INTO chambers (code, name, kind, archived_at)
        SELECT code, name, kind, CASE WHEN archived THEN CURRENT_TIMESTAMP ELSE NULL END
        FROM catalog
        ON CONFLICT (code) DO NOTHING;
        "#,
    )
    .unprepared()
    .await?;
    Ok(())
}
