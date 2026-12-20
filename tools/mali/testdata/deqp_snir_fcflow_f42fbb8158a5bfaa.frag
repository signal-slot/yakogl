varying mediump vec4 v_coords;
uniform mediump int ui_zero, ui_one;

void main()
{
    mediump vec4 coords = v_coords;
    mediump mat2 tmp;
    tmp[ui_zero]  = vec2(coords);
    tmp[ui_one]   = vec2(coords.yzwx) * 0.5;
    mediump vec2 res = vec2(0.0);
    res += tmp[ui_zero];
    res += tmp[ui_one];
    gl_FragColor = vec4(res, 0.0, 1.0);
}
