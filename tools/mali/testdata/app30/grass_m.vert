attribute vec3 a_pos;
attribute vec2 a_uv;
attribute vec4 a_blade;
uniform mat4 u_view_proj;
uniform float u_time;
uniform vec2 u_wind;
varying vec2 v_uv;
varying float v_shade;
void main() {
    float s = sin(a_blade.w);
    float c = cos(a_blade.w);
    vec3 p = vec3(c * a_pos.x - s * a_pos.z, a_pos.y, s * a_pos.x + c * a_pos.z) + a_blade.xyz;
    float bend = a_uv.y * a_uv.y;
    float phase = u_time * 1.7 + dot(a_blade.xz, vec2(0.8, 0.45));
    p.xz += u_wind * bend * (0.6 + 0.4 * sin(phase));
    v_uv = a_uv;
    v_shade = mix(0.35, 1.0, a_uv.y);
    gl_Position = u_view_proj * vec4(p, 1.0);
}
