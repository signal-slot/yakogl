precision mediump int;
uniform mediump int ui_zero, ui_one, ui_two, ui_three;
varying mediump vec3 var[4];

void main()
{
    mediump vec3 res = vec3(0.0);
    res += var[ui_zero];
    res += var[ui_one];
    res += var[ui_two];
    res += var[ui_three];
    gl_FragColor = vec4(res, 1.0);
}
