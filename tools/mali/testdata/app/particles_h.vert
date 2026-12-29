attribute vec3 a_origin;
attribute vec3 a_velocity;
attribute vec2 a_life;
uniform mat4 u_viewProj;
uniform vec3 u_gravity;
uniform float u_time;
uniform float u_pointScale;
varying float v_age;
void main() {
    float t = mod(u_time - a_life.x, a_life.y);
    v_age = t / a_life.y;
    vec3 p = a_origin + a_velocity * t + 0.5 * u_gravity * t * t;
    gl_Position = u_viewProj * vec4(p, 1.0);
    gl_PointSize = clamp(u_pointScale * (1.0 - v_age) / gl_Position.w, 1.0, 64.0);
}
