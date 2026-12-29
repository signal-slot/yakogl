precision mediump float;
varying vec3 v_pos;
varying vec3 v_normal;
varying vec2 v_uv;
uniform sampler2D u_side;
uniform sampler2D u_top;
uniform float u_scale;
void main() {
    vec3 n = normalize(v_normal);
    vec3 w = pow(abs(n), vec3(4.0));
    w /= w.x + w.y + w.z;
    vec3 p = v_pos * u_scale;
    vec4 c = texture2D(u_side, p.zy) * w.x;
    c += texture2D(u_top, p.xz) * w.y;
    c += texture2D(u_side, p.xy) * w.z;
    gl_FragColor = vec4(c.rgb * (0.4 + 0.6 * max(n.y, 0.0)), 1.0);
}
