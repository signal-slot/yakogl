precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_tex;
uniform float u_levels;
uniform float u_matrix[16];
float threshold(vec2 p) {
    int x = int(mod(p.x, 4.0));
    int y = int(mod(p.y, 4.0));
    int k = y * 4 + x;
    for (int i = 0; i < 16; i++) {
        if (i == k) return u_matrix[i];
    }
    return 0.0;
}
void main() {
    vec3 c = texture2D(u_tex, v_uv).rgb + (threshold(gl_FragCoord.xy) - 0.5) / u_levels;
    gl_FragColor = vec4(floor(c * u_levels + 0.5) / u_levels, 1.0);
}
