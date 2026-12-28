precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_tex;
uniform vec2 u_texel;
uniform mat3 u_kernel;
uniform float u_bias;
void main() {
    vec3 acc = vec3(0.0);
    for (int y = 0; y < 3; y++) {
        for (int x = 0; x < 3; x++) {
            vec2 o = vec2(float(x) - 1.0, float(y) - 1.0) * u_texel;
            acc += texture2D(u_tex, v_uv + o).rgb * u_kernel[y][x];
        }
    }
    gl_FragColor = vec4(clamp(acc + u_bias, 0.0, 1.0), texture2D(u_tex, v_uv).a);
}
