precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_y;
uniform sampler2D u_u;
uniform sampler2D u_v;
const mat3 to_rgb = mat3(1.164, 1.164, 1.164, 0.0, -0.392, 2.017, 1.596, -0.813, 0.0);
void main() {
    vec3 yuv;
    yuv.x = texture2D(u_y, v_uv).r - 0.0625;
    yuv.y = texture2D(u_u, v_uv).r - 0.5;
    yuv.z = texture2D(u_v, v_uv).r - 0.5;
    gl_FragColor = vec4(to_rgb * yuv, 1.0);
}
