attribute vec2 a_pos;
uniform mat4 u_viewProj;
uniform float u_time;
struct Wave { vec2 dir; float amp; float freq; float speed; };
uniform Wave u_waves[4];
varying vec3 v_world;
varying vec3 v_normal;
void main() {
    float h = 0.0;
    vec2 slope = vec2(0.0);
    for (int i = 0; i < 4; i++) {
        float ph = dot(u_waves[i].dir, a_pos) * u_waves[i].freq + u_time * u_waves[i].speed;
        h += u_waves[i].amp * sin(ph);
        slope += u_waves[i].dir * (u_waves[i].amp * u_waves[i].freq * cos(ph));
    }
    v_world = vec3(a_pos.x, h, a_pos.y);
    v_normal = normalize(vec3(-slope.x, 1.0, -slope.y));
    gl_Position = u_viewProj * vec4(v_world, 1.0);
}
