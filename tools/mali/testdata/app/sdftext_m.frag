precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_glyphs;
uniform vec4 u_fill;
uniform vec4 u_outline;
uniform vec2 u_edge;
uniform vec2 u_shadowOffset;
float cover(vec2 uv, float edge) {
    float d = texture2D(u_glyphs, uv).a;
    return smoothstep(edge - u_edge.y, edge + u_edge.y, d);
}
void main() {
    float fill = cover(v_uv, 0.5);
    float line = cover(v_uv, 0.5 - u_edge.x);
    float shade = cover(v_uv - u_shadowOffset, 0.45) * 0.5;
    vec4 c = mix(u_outline, u_fill, fill);
    c.a *= line;
    gl_FragColor = c + vec4(0.0, 0.0, 0.0, shade) * (1.0 - c.a);
}
