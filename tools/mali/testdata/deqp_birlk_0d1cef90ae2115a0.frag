varying mediump vec4 v_coords;
uniform mediump int ui_zero, ui_one, ui_two, ui_three;

void main()
{
    mediump vec4 coords = v_coords;
    mediump mat4 tmp;
    tmp[ui_zero]  = vec4(coords);
    tmp[ui_one]   = vec4(coords.yzwx) * 0.5;
    tmp[ui_two]   = vec4(coords.zwxy) * 0.25;
    tmp[ui_three] = vec4(coords.wxyz) * 0.125;
    mediump vec4 res = vec4(0.0);
    res += tmp[ui_zero];
    res += tmp[ui_one];
    res += tmp[ui_two];
    res += tmp[ui_three];
    gl_FragColor = vec4(res);
}
