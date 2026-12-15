#version 100
/* plan #508 study-tex-terrain: a tiled, normal-mapped surface lit by one
 * point light (original reduction of glmark2 terrain fs 4d26's whole shape:
 * five look-ups, four at one affine coordinate, the tangent frame, a light
 * loop of one, its range test on a uniform, a highp light vector, a
 * specular power, the ambient term)
 * (tools/mali/deqp_ref.sh --instrument shim, Mesa 26.2.1; family TEX_MULTI,
 * docs/notes/mali-tilt-shift.md). */
precision mediump float;
uniform vec3 u_amb;
uniform vec3 u_dif;
uniform vec3 u_spe;
uniform float u_gloss;
uniform float u_alpha;
uniform sampler2D u_grass;
uniform sampler2D u_rock;
uniform sampler2D u_bumps;
uniform sampler2D u_unused;
uniform sampler2D u_shine;
uniform sampler2D u_blend;
uniform float u_bumpiness;
uniform vec2 u_tile;
uniform vec2 u_shift;
varying vec3 v_t;
varying vec3 v_b;
varying vec3 v_n;
varying vec2 v_uv;
uniform vec3 u_sky;
uniform mat4 u_view;
uniform vec3 u_lcol[1];
uniform vec3 u_lpos[1];
uniform float u_lrange[1];
varying vec3 v_eye;
void main() {
    vec4 colour = vec4(vec3(1.0), u_alpha);
    vec2 st = u_tile * v_uv + u_shift;
    vec3 bump = texture2D(u_bumps, st).xyz * 2.0 - 1.0;
    bump.xy *= u_bumpiness;
    bump = normalize(bump);
    vec4 g = texture2D(u_grass, st);
    vec4 r = texture2D(u_rock, st);
    colour = colour * mix(g, r, 1.0 - texture2D(u_blend, v_uv));
    vec3 shine = texture2D(u_shine, st).xyz;
    vec3 n = normalize(mat3(v_t, v_b, v_n) * bump);
    vec3 eye = normalize(v_eye);
    vec3 dif = vec3(0.0);
    vec3 spe = vec3(0.0);
    for (int k = 0; k < 1; k++) {
        vec4 lp = u_view * vec4(u_lpos[k], 1.0);
        highp vec3 l = lp.xyz + v_eye.xyz;
        float fall = 1.0;
        if (u_lrange[k] > 0.0)
            fall = 1.0 - min(length(l) / u_lrange[k], 1.0);
        l = normalize(l);
        vec3 h = normalize(l + eye);
        float nh = max(dot(n, h), 0.0);
        float nl = max(dot(n, l), 0.0);
        float sw = shine.r * pow(nh, u_gloss);
        dif += fall * u_lcol[k] * u_dif * nl;
        spe += fall * u_lcol[k] * u_spe * sw * nl;
    }
    colour.xyz = colour.xyz * (dif + u_sky * u_amb + spe);
    gl_FragColor = colour;
}
