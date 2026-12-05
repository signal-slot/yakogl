varying mediump vec4 v_coords;
uniform mediump int ui_zero, ui_one;

void main()
{
    mediump vec2 coords = vec2(v_coords);
    mediump vec2 tmp;
    tmp = coords.xy * vec4(1.0, 0.5, 0.25, 0.125).xy;
    mediump float res = 0.0;
    res += tmp[ui_zero];
    res += tmp[ui_one];
    gl_FragColor = vec4(vec3(res), 1.0);
}
