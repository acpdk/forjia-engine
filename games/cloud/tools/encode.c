/* EXPERIMENT: compresses raw pictures as a cloud server would, with what the engine knows.
 * encode IN|- OUT|- W H FPS KBPS PRESET ME RANGE HINTS|- IMPORTANCE|-
 * With OUT `-` it is a live server: after each picture it writes the 4 bytes of the length of its packet. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "x264.h"

static double now( void )
{
    struct timespec t;
    clock_gettime( CLOCK_MONOTONIC, &t );
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}
static int by_size( const void *a, const void *b ) { double d = *(double*)a - *(double*)b; return ( d > 0 ) - ( d < 0 ); }

int main( int argc, char **v )
{
    if( argc < 12 ) return 2;
    int w = atoi( v[3] ), h = atoi( v[4] ), fps = atoi( v[5] ), kbps = atoi( v[6] ), live = !strcmp( v[2], "-" );
    x264_param_t p;
    if( x264_param_default_preset( &p, v[7], "zerolatency" ) < 0 ) return 2;
    p.i_width = w; p.i_height = h; p.i_fps_num = fps; p.i_fps_den = 1; p.i_csp = X264_CSP_I420;
    p.i_keyint_max = X264_KEYINT_MAX_INFINITE; p.i_frame_reference = 1; p.b_repeat_headers = 1; p.b_annexb = 1;
    p.i_log_level = X264_LOG_ERROR; p.i_scenecut_threshold = 0;
    if( strcmp( v[8], "-" ) ) x264_param_parse( &p, "me", v[8] );
    if( atoi( v[9] ) ) p.analyse.i_me_range = atoi( v[9] );
    /* Constant rate, and a picture may take twice its share: more would arrive late. */
    p.rc.i_rc_method = X264_RC_ABR; p.rc.i_bitrate = kbps; p.rc.i_vbv_max_bitrate = kbps;
    p.rc.i_vbv_buffer_size = 2 * kbps / fps; p.rc.f_vbv_buffer_init = 1;
    p.rc.i_aq_mode = X264_AQ_VARIANCE;
    x264_param_apply_profile( &p, "high" );
    x264_t *e = x264_encoder_open( &p );
    if( !e ) return 3;
    FILE *in = strcmp( v[1], "-" ) ? fopen( v[1], "rb" ) : stdin, *out = live ? NULL : fopen( v[2], "wb" );
    FILE *hints = strcmp( v[10], "-" ) ? fopen( v[10], "rb" ) : NULL, *importance = strcmp( v[11], "-" ) ? fopen( v[11], "rb" ) : NULL;
    int blocks = ( ( w + 15 ) / 16 ) * ( ( h + 15 ) / 16 ), n = 0;
    int16_t (*moves)[2] = malloc( blocks * 4 );
    float *offsets = malloc( blocks * sizeof(float) );
    double *times = malloc( 100000 * sizeof(double) ), bytes = 0, biggest = 0;
    x264_picture_t pic, done;
    x264_picture_alloc( &pic, X264_CSP_I420, w, h );
    uint8_t *raw = malloc( w * h * 3 / 2 );
    while( fread( raw, w * h * 3 / 2, 1, in ) == 1 && n < 100000 )
    {
        double start = now();
        uint8_t *from = raw;
        for( int c = 0; c < 3; c++ )
            for( int y = 0; y < ( c ? h / 2 : h ); y++, from += c ? w / 2 : w )
                memcpy( pic.img.plane[c] + y * pic.img.i_stride[c], from, c ? w / 2 : w );
        x264_engine_hints = hints && fread( moves, blocks * 4, 1, hints ) == 1 ? moves : NULL;
        pic.prop.quant_offsets = importance && fread( offsets, blocks * sizeof(float), 1, importance ) == 1 ? offsets : NULL;
        pic.i_pts = n;
        x264_nal_t *nal; int count;
        int size = x264_encoder_encode( e, &nal, &count, &pic, &done );
        if( size < 0 ) return 4;
        times[n++] = now() - start;
        bytes += size;
        if( n > 1 && size > biggest ) biggest = size;
        if( live ) { uint32_t length = size; fwrite( &length, 4, 1, stdout ); fflush( stdout ); }
        else fwrite( nal[0].p_payload, size, 1, out );
    }
    if( out ) fclose( out );
    qsort( times, n, sizeof(double), by_size );
    if( n ) fprintf( stderr, "{\"kbps\": %.0f, \"encode_ms\": %.2f, \"encode_ms_99\": %.2f, \"biggest_kb\": %.1f}\n",
             bytes * 8 * fps / n / 1000, times[n / 2], times[n * 99 / 100], biggest / 1000 );
    return 0;
}
