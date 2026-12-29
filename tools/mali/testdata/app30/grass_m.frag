precision mediump float;
varying vec2 v_uv;
varying float v_shade;
uniform sampler2D u_blade;
void main() {
    vec4 c = texture2D(u_blade, v_uv);
    if (c.a < 0.5)
        discard;
    gl_FragColor = vec4(c.rgb * v_shade, 1.0);
}
