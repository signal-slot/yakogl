attribute vec3 a_pos;
attribute vec3 a_normal;
uniform mat4 u_mvp;
uniform mat3 u_normal;
uniform vec2 u_pixel;
uniform float u_width;
void main() {
    vec4 p = u_mvp * vec4(a_pos, 1.0);
    vec2 d = normalize((u_normal * a_normal).xy);
    p.xy += d * u_pixel * u_width * p.w;
    gl_Position = p;
}
