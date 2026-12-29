precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_image;
uniform vec2 u_texel;
uniform float u_amount;
void main() {
    vec4 c = texture2D(u_image, v_uv);
    vec3 around = vec3(0.0);
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            around += texture2D(u_image, v_uv + vec2(x, y) * u_texel).rgb;
        }
    }
    vec3 detail = c.rgb - around / 9.0;
    gl_FragColor = vec4(clamp(c.rgb + detail * u_amount, 0.0, 1.0), c.a);
}
