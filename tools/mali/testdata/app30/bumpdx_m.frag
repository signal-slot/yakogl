#extension GL_OES_standard_derivatives : enable
precision mediump float;
varying vec3 v_pos;
varying vec3 v_normal;
varying vec2 v_uv;
uniform sampler2D u_bump;
uniform vec3 u_sun;
mat3 frame(vec3 n, vec3 p, vec2 uv) {
    vec3 px = dFdx(p);
    vec3 py = dFdy(p);
    vec2 ux = dFdx(uv);
    vec2 uy = dFdy(uv);
    vec3 a = cross(py, n);
    vec3 b = cross(n, px);
    vec3 t = a * ux.x + b * uy.x;
    vec3 s = a * ux.y + b * uy.y;
    float k = inversesqrt(max(dot(t, t), dot(s, s)));
    return mat3(t * k, s * k, n);
}
void main() {
    vec3 n = normalize(v_normal);
    vec3 m = texture2D(u_bump, v_uv).xyz * 2.0 - 1.0;
    n = normalize(frame(n, v_pos, v_uv) * m);
    gl_FragColor = vec4(vec3(0.1 + 0.9 * max(dot(n, u_sun), 0.0)), 1.0);
}
