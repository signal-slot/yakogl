precision mediump int;
uniform mediump int ui_zero, ui_one, ui_two, ui_three;
varying mediump float var[4];

void main()
{
    mediump float res = float(0.0);
    res += var[ui_zero];
    res += var[ui_one];
    res += var[ui_two];
    res += var[ui_three];
    gl_FragColor = vec4(res, 0.0, 0.0, 1.0);
}
