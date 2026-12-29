precision mediump float;
varying vec2 v_uv;
uniform float u_value;
uniform vec3 u_needle;
uniform vec3 u_marks;
const float SWEEP = 4.1887902;
void main() {
    vec2 p = v_uv * 2.0 - 1.0;
    float r = length(p);
    float a = atan(p.x, p.y) + SWEEP * 0.5;
    float t = a / SWEEP;
    float at = abs(fract(t * 10.0 + 0.5) - 0.5) / 10.0 * SWEEP * r;
    float mark = (1.0 - smoothstep(0.006, 0.012, at)) * step(0.8, r) * step(r, 0.95);
    mark *= step(-0.01, t) * step(t, 1.01);
    float turn = (u_value - 0.5) * SWEEP;
    vec2 dir = vec2(sin(turn), cos(turn));
    float along = dot(p, dir);
    float across = abs(p.x * dir.y - p.y * dir.x);
    float needle = (1.0 - smoothstep(0.01, 0.02, across)) * step(0.0, along) * step(along, 0.75);
    vec3 c = u_marks * mark;
    c = mix(c, u_needle, needle);
    c = mix(c, vec3(0.1), 1.0 - smoothstep(0.07, 0.08, r));
    gl_FragColor = vec4(c, 1.0);
}
