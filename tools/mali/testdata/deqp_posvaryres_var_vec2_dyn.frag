precision mediump int;
uniform mediump int ui_zero, ui_one, ui_two, ui_three;
varying mediump vec2 var[4];

void main()
{
    mediump vec2 res = vec2(0.0);
    res += var[ui_zero];
    res += var[ui_one];
    res += var[ui_two];
    res += var[ui_three];
    gl_FragColor = vec4(res, 0.0, 1.0);
}
