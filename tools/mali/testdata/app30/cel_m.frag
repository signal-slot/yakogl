precision mediump float;
varying vec3 v_pos;
varying vec3 v_normal;
varying vec2 v_uv;
uniform sampler2D u_ramp;
uniform vec3 u_sun;
uniform vec3 u_eye;
uniform vec4 u_base;
void main() {
    vec3 n = normalize(v_normal);
    float lit = dot(n, u_sun) * 0.5 + 0.5;
    vec3 band = texture2D(u_ramp, vec2(lit, 0.5)).rgb;
    float rim = 1.0 - max(dot(n, normalize(u_eye - v_pos)), 0.0);
    vec3 c = u_base.rgb * band;
    if (rim > 0.7)
        c *= 0.2;
    gl_FragColor = vec4(c, u_base.a);
}
