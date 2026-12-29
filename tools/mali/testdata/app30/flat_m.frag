#extension GL_OES_standard_derivatives : enable
precision mediump float;
varying vec3 v_pos;
varying vec3 v_normal;
varying vec2 v_uv;
uniform vec3 u_sun;
uniform vec3 u_color;
void main() {
    vec3 n = normalize(cross(dFdx(v_pos), dFdy(v_pos)));
    float light = max(dot(n, normalize(u_sun)), 0.0);
    gl_FragColor = vec4(u_color * (0.2 + 0.8 * light), 1.0);
}
