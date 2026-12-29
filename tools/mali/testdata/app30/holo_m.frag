precision mediump float;
varying vec3 v_pos;
varying vec3 v_normal;
varying vec2 v_uv;
uniform vec3 u_eye;
uniform vec4 u_glow;
uniform float u_time;
void main() {
    float facing = abs(dot(normalize(v_normal), normalize(u_eye - v_pos)));
    float rim = pow(1.0 - facing, 2.5);
    float line = step(0.5, fract(v_pos.y * 40.0 - u_time * 2.0));
    float flicker = 0.9 + 0.1 * sin(u_time * 50.0);
    float a = (rim + 0.15 * line) * flicker;
    gl_FragColor = vec4(u_glow.rgb * a, a * u_glow.a);
}
