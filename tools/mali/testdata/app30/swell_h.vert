attribute vec2 a_pos;
uniform mat4 u_view_proj;
uniform float u_time;
uniform vec4 u_wave[4];
varying vec3 v_pos;
varying vec3 v_normal;
void main() {
    vec3 p = vec3(a_pos.x, 0.0, a_pos.y);
    vec3 n = vec3(0.0, 1.0, 0.0);
    for (int i = 0; i < 4; i++) {
        vec4 w = u_wave[i];
        float k = 6.2831853 / w.w;
        float f = k * (dot(w.xy, a_pos) - sqrt(9.8 / k) * u_time);
        float a = w.z / k;
        p += vec3(w.x * a * cos(f), a * sin(f), w.y * a * cos(f));
        n -= vec3(w.x * w.z * cos(f), w.z * sin(f), w.y * w.z * cos(f));
    }
    v_pos = p;
    v_normal = n;
    gl_Position = u_view_proj * vec4(p, 1.0);
}
